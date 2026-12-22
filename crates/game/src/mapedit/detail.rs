//! The auto-detail layer in the editor (`world::detail_layer`): the Build tool's blocks and
//! old-style buildings, the stroke edits and the Dig and Ground tools lay the detail round what
//! they changed again in their own undo step (`relay_detail`; a Dig or Ground stroke does it
//! once, when it ends).
//! Editing a terrain record itself (its pattern) lays nothing: the next edit or Re-roll detail
//! does. Re-roll detail lays every detail piece and railing again from a new detail seed, one
//! undo step that moves no block, stroke or wall. With detail switched off (the Solve section)
//! neither lays anything; switched on again, it lays round all that changed meanwhile.

use world::auto_detail;
use world::detail_layer;

use super::solve::Layer;
use super::{mark, MapEditor};

impl MapEditor {
    /// The detail round what changed since the last undo step was taken (the map as it was
    /// then against the map as it is) laid again: what to add to the status line, if anything
    /// couldn't be laid (said in the Solve section too) or detail is off.
    pub(super) fn relay_detail(&mut self) -> Option<String> {
        if !self.solve.is_on(Layer::Detail) {
            self.detail_skipped();
            return Some("; detail is off, so none was laid".into());
        }
        let before = auto_detail::slots(self.undo.last()?, &self.content);
        match detail_layer::relay(&mut self.map, &self.content, &before) {
            Ok(r) if r.unlaid.is_empty() => {
                self.solved(Layer::Detail);
                None
            }
            Ok(r) => {
                let n = r.unlaid.len();
                let first = r.unlaid[0].report.headline();
                for u in r.unlaid {
                    self.said(u.report);
                }
                Some(format!("; detail round {n} place{} can't be laid, the old pieces stay: {first}", if n == 1 { "" } else { "s" }))
            }
            Err(e) => Some(format!("; no detail laid: {e}")),
        }
    }

    /// Re-roll detail: the detail seed goes up by one and every detail piece and railing is
    /// laid again from it; one undo step.
    pub(super) fn reroll_detail(&mut self) {
        if !self.solve.is_on(Layer::Detail) {
            self.status = "Detail: not re-rolled, detail is off".into();
            return;
        }
        self.checkpoint();
        match detail_layer::reroll(&mut self.map, &self.content) {
            Ok((laid, baked)) => {
                let seed = self.map.detail_seed();
                let stuck = laid.unlaid.len() + baked.failed.len();
                if stuck == 0 {
                    self.solved(Layer::Detail);
                }
                for u in laid.unlaid {
                    self.said(u.report);
                }
                self.status = match stuck {
                    0 => format!("Detail: re-rolled (seed {seed})"),
                    n => format!("Detail: re-rolled (seed {seed}); {n} part{} couldn't be laid and keep their old pieces", if n == 1 { "" } else { "s" }),
                };
            }
            Err(e) => self.status = format!("Detail: not re-rolled: {e}"),
        }
        self.everything_changed();
    }

    /// The Re-roll detail button, under the tools whose edits lay detail.
    pub(super) fn detail_reroll_button(&mut self, ui: &mut egui::Ui) {
        let on = self.solve.is_on(Layer::Detail);
        let r = ui
            .add_enabled(on, egui::Button::new("Re-roll detail"))
            .on_hover_text("Lay every detail piece and railing again with another seed; blocks, strokes and walls stay (one undo step)")
            .on_disabled_hover_text("Detail is off: switch it on to lay pieces");
        mark("uiDetailReroll", &r);
        if r.clicked() {
            self.reroll_detail();
        }
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;
    use std::sync::Arc;

    use content::{Content, ModuleLayer, ModulePut};
    use glam::Vec3;
    use world::auto_detail::Slot;
    use world::WorldMap;

    use super::super::{MapEditor, Tool};

    fn game_content() -> Content {
        content::disk::load(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."))
    }

    /// The game's content and three detail pieces that read the ground: a tuft on grass cells
    /// (`scatter`), a lip along the tops of drops (`cliff_top`) and the lip's post.
    fn with_tufts_and_lips() -> Content {
        let mut c = game_content();
        for (id, slot, needs, sockets) in [
            ("tuft", "cell", vec!["scatter"], vec![]),
            ("lip", "edge", vec!["cliff_top"], vec![("start", "lip|none"), ("end", "lip|none")]),
            ("lip_post", "vertex", vec![], vec![("join", "lip")]),
        ] {
            let m = content::Module {
                id: id.into(),
                layer: ModuleLayer::Detail,
                slot: slot.into(),
                mesh: format!("models/{id}.glb"),
                weight: 20,
                needs: needs.into_iter().map(String::from).collect(),
                sockets: content::Faces(sockets.into_iter().map(|(k, v)| (k.to_string(), v.to_string())).collect()),
                ..Default::default()
            };
            c.modules.put(m, content::Space::Content);
        }
        c
    }

    /// An editor on a flat grass field of 12 by 10 at level 1, its detail laid (tufts on the
    /// cells) and no undo step yet.
    fn editor() -> MapEditor {
        let dir = std::env::temp_dir().join("battle-frontier-detail");
        let mut ed = MapEditor::new(Arc::new(with_tufts_and_lips()), None, crate::platform::Files::new(dir.to_str().unwrap()));
        let mut map = WorldMap::new("tuft_field", "Tuft field", 12, 10, "grass");
        map.level.iter_mut().for_each(|l| *l = 1);
        ed.map = map;
        ed.level = 1;
        world::detail_layer::relay(&mut ed.map, &ed.content, &[]).unwrap();
        assert!(detail(&ed).iter().filter(|p| p.module == "tuft").count() > 60, "the field laid: {:?}", detail(&ed));
        assert!(stale(&ed).is_empty(), "{:?}", stale(&ed));
        ed.undo.clear();
        ed
    }

    fn detail(ed: &MapEditor) -> Vec<ModulePut> {
        ed.map.modules.iter().filter(|p| p.layer == ModuleLayer::Detail).cloned().collect()
    }

    /// The detail records standing on no slot of the map as it is, or on one whose tags no
    /// longer hold what the piece needs: what an edit left behind. Empty when the detail agrees
    /// with the ground, the terrain and the buildings.
    fn stale(ed: &MapEditor) -> Vec<String> {
        let slots = world::auto_detail::slots(&ed.map, &ed.content);
        detail(ed)
            .iter()
            .filter(|r| !r.by_hand)
            .filter(|r| {
                let needs = ed.content.modules.get(&r.module).map(|m| m.needs.clone()).unwrap_or_default();
                !slots.iter().any(|s| s.at == r.at && s.slab == r.slab as i32 && needs.iter().all(|n| n.split('|').any(|t| s.has(t))))
            })
            .map(|r| format!("{} at {},{} slab {}", r.module, r.at[0], r.at[1], r.slab))
            .collect()
    }

    /// The slots tagged `tag` holding no detail record: what an edit opened and nothing filled.
    fn bare(ed: &MapEditor, tag: &str) -> Vec<Slot> {
        let records = detail(ed);
        world::auto_detail::slots(&ed.map, &ed.content).into_iter().filter(|s| s.has(tag) && !records.iter().any(|r| r.at == s.at && r.slab as i32 == s.slab)).collect()
    }

    /// Where the detail pieces stand, at a glance (module, half cells, slab).
    fn where_laid(ed: &MapEditor) -> Vec<String> {
        detail(ed).iter().map(|r| format!("{} {},{} s{}", r.module, r.at[0], r.at[1], r.slab)).collect()
    }

    /// A Ground tool stroke over `cells` as `tool_input` (mapedit.rs, `Tool::Ground`) and the
    /// release give it: the checkpoint at the press, each cell painted along the line from the
    /// last, then the release's bookkeeping. One undo step.
    fn ground_stroke(ed: &mut MapEditor, cells: &[(i32, i32)]) {
        ed.tool = Tool::Ground;
        for (k, &c) in cells.iter().enumerate() {
            ed.ground_hit = Some(c);
            if k == 0 {
                ed.checkpoint();
                ed.stroke = true;
            }
            for c in ed.line_to(c) {
                if ed.map.inside(c.0, c.1) {
                    ed.paint_ground(c);
                }
            }
        }
        // the release (mapedit.rs, `primary_released`)
        ed.ground_stroke_ends();
        ed.stroke = false;
        ed.stroke_ground = false;
        ed.last_cell = None;
    }

    /// Straight down onto a cell, from high above.
    fn down(x: i32, z: i32) -> (Vec3, Vec3) {
        (Vec3::new(x as f32 + 0.5, 30.0, z as f32 + 0.5), Vec3::NEG_Y)
    }

    /// A Dig tool press on `cell` and the release, as dig.rs's tests drive it.
    fn dig_click(ed: &mut MapEditor, (x, z): (i32, i32)) {
        ed.tool = Tool::Dig;
        let (o, d) = down(x, z);
        ed.dig_input(o, d, true, true, true);
        ed.dig_stroke_ends();
        ed.stroke = false;
        ed.last_cell = None;
    }

    /// The Ground tool raising a row of grass cells a level: the tufts on them stood on the
    /// old ground (their slot is on the new level now) and the new drops round the row have
    /// their lips laid, in the stroke's own undo step.
    #[test]
    fn a_ground_level_stroke_relays_the_detail_on_and_round_it() {
        let mut ed = editor();
        ed.level = 2;
        ed.set_level = true;
        ground_stroke(&mut ed, &[(3, 4), (6, 4)]);
        assert_eq!(ed.map.level_at(4, 4), Some(2), "the row raised");
        assert_eq!(ed.undo.len(), 1, "one undo step");
        assert!(stale(&ed).is_empty(), "tufts left on the old ground: {:?}\n{}", stale(&ed), ed.status);
        let drops = bare(&ed, "cliff_top");
        assert!(drops.len() < 10, "no lip on {} of the row's {} drops: {:?}", drops.len(), world::auto_detail::cliff_edges(&ed.map).len(), drops);
        assert!(detail(&ed).iter().any(|p| p.module == "lip"), "{:?}", where_laid(&ed));
    }

    /// The Ground tool painting dirt over grass cells: the tufts on them (grass only) go, in
    /// the stroke's own undo step.
    #[test]
    fn a_terrain_stroke_takes_the_tufts_off_the_dirt() {
        let mut ed = editor();
        ed.terrain = "dirt".into();
        ed.set_level = false;
        ground_stroke(&mut ed, &[(3, 4), (6, 4)]);
        assert_eq!(ed.map.terrain_at(4, 4), Some("dirt"), "the row painted");
        assert_eq!(ed.map.level_at(4, 4), Some(1), "the level kept");
        assert_eq!(ed.undo.len(), 1, "one undo step");
        assert!(stale(&ed).is_empty(), "tufts left on the dirt: {:?}\n{}", stale(&ed), ed.status);
        assert!(detail(&ed).iter().any(|p| p.module == "tuft" && p.at[1] == 2 * 4 + 1 && p.at[0] > 2 * 6 + 1), "the grass beyond the row keeps its tufts: {:?}", where_laid(&ed));
    }

    /// The Dig tool lowering a cell a level: the tuft on it stood on the old ground, and the
    /// pit's four drops have their lips laid, in the stroke's own undo step.
    #[test]
    fn a_dig_relays_the_detail_on_and_round_the_pit() {
        let mut ed = editor();
        dig_click(&mut ed, (4, 4));
        assert_eq!(ed.map.level_at(4, 4), Some(0), "lowered: {}", ed.status);
        assert_eq!(ed.undo.len(), 1, "one undo step");
        assert!(stale(&ed).is_empty(), "a tuft left on the old ground: {:?}\n{}", stale(&ed), ed.status);
        assert_eq!(world::auto_detail::cliff_edges(&ed.map).len(), 4, "the pit's four drops");
        assert!(detail(&ed).iter().any(|p| p.module == "lip"), "no lip round the pit: {:?}", where_laid(&ed));
    }

    /// The Build tool putting a building on grass cells: a building's cells have no cell slot,
    /// so the tufts under it go, in the placing's own undo step.
    #[test]
    fn a_building_placed_takes_the_tufts_under_it() {
        let mut ed = editor();
        ed.start_building(None);
        ed.draft.as_mut().unwrap().cells = (0..3).flat_map(|x| (0..2).map(move |z| (3 + x, 4 + z))).collect();
        ed.open_design();
        ed.confirm_building();
        assert!(ed.draft.is_none(), "{}", ed.status);
        assert_eq!(ed.map.buildings.len(), 1);
        assert_eq!(ed.undo.len(), 1, "one undo step");
        let under: Vec<String> = detail(&ed).iter().filter(|p| p.module == "tuft" && (3..6).contains(&(p.at[0] / 2)) && (4..6).contains(&(p.at[1] / 2))).map(|p| format!("{},{}", p.at[0], p.at[1])).collect();
        assert!(under.is_empty(), "tufts left under the building: {under:?}\n{}", ed.status);
        assert!(stale(&ed).is_empty(), "{:?}", stale(&ed));
    }

    /// A building of 4 by 3 cells from (3, 3), its upper floor with a wood-railed hole, put on
    /// the field and confirmed; the undo steps cleared.
    fn railed_building(ed: &mut MapEditor) {
        ed.start_building(None);
        ed.draft.as_mut().unwrap().cells = (0..4).flat_map(|x| (0..3).map(move |z| (3 + x, 3 + z))).collect();
        ed.open_design();
        let hole = content::Hole { cell: [1, 1], railing: "wood".into() };
        ed.draft.as_mut().unwrap().b.floors.push(content::Floor { tile: "wood_floor".into(), holes: vec![hole], ..Default::default() });
        ed.confirm_building();
        assert!(ed.draft.is_none(), "{}", ed.status);
        assert!(!ed.map.buildings[0].floors[1].railings.is_empty(), "the hole's railing put together");
        ed.undo.clear();
    }

    /// The detail records the map is saved with that are a building's railings.
    fn railing_records(ed: &MapEditor) -> usize {
        ed.map.records().0.modules.len() - ed.map.modules.len()
    }

    /// The tufts on the cells (3..7, 3..6), where the railed building stands.
    fn tufts_under(ed: &MapEditor) -> usize {
        detail(ed).iter().filter(|p| p.module == "tuft" && (3..7).contains(&(p.at[0] / 2)) && (3..6).contains(&(p.at[1] / 2))).count()
    }

    /// Deleting a building: the detail on its hole's railing goes with it and tufts are laid on
    /// the cells it stood on, in one undo step; undo brings the building, its railing and the
    /// detail back as they were.
    #[test]
    fn a_building_deleted_takes_its_railing_and_undo_brings_it_back() {
        let mut ed = editor();
        railed_building(&mut ed);
        let railings = railing_records(&ed);
        assert!(railings > 0, "the railing saved as detail records");
        assert_eq!(tufts_under(&ed), 0, "no tuft under the building");
        let was = content::to_text(&ed.map.records().0);
        ed.delete_building(0);
        assert!(ed.map.buildings.is_empty());
        assert_eq!(ed.undo.len(), 1, "one undo step");
        assert_eq!(railing_records(&ed), 0, "the railing's detail went with the building");
        assert!(stale(&ed).is_empty(), "{:?}", stale(&ed));
        assert!(tufts_under(&ed) > 0, "tufts laid where it stood: {}\n{:?}", ed.status, where_laid(&ed));
        ed.undo();
        assert_eq!(ed.map.buildings.len(), 1);
        assert_eq!(railing_records(&ed), railings, "the railing back");
        assert_eq!(content::to_text(&ed.map.records().0), was, "the map back as it was");
    }

    /// A building turned a quarter back (Q: three quarters forward) is one undo step, and the
    /// detail follows its cells.
    #[test]
    fn a_building_turned_back_is_one_undo_step_with_its_detail() {
        let mut ed = editor();
        railed_building(&mut ed);
        ed.turn_building(0, 3);
        assert_eq!(ed.map.buildings[0].map_cells().len(), 12, "{}", ed.status);
        assert_eq!(ed.undo.len(), 1, "one undo step");
        assert!(stale(&ed).is_empty(), "{:?}", stale(&ed));
        let cells = ed.map.buildings[0].map_cells();
        let under = detail(&ed).iter().filter(|p| p.module == "tuft" && cells.contains(&(p.at[0] / 2, p.at[1] / 2))).count();
        assert_eq!(under, 0, "no tuft under the turned building: {}", ed.status);
    }

    /// A tuft put by hand (`by_hand`) on a cell the Ground tool paints dirt over stays as it
    /// was, byte for byte, though its cell holds no grass any more; the tufts round it go.
    #[test]
    fn a_tuft_put_by_hand_stays_through_a_ground_stroke_over_it() {
        let mut ed = editor();
        let i = ed.map.modules.iter().position(|p| p.module == "tuft" && p.at == [9, 9]).expect("a tuft on cell (4, 4)");
        ed.map.modules[i].by_hand = true;
        let pinned = content::to_text(&ed.map.modules[i]);
        ed.terrain = "dirt".into();
        ed.set_level = false;
        ground_stroke(&mut ed, &[(3, 4), (6, 4)]);
        assert_eq!(ed.map.terrain_at(4, 4), Some("dirt"), "the cell painted");
        let kept: Vec<String> = ed.map.modules.iter().filter(|p| p.at == [9, 9]).map(content::to_text).collect();
        assert_eq!(kept, vec![pinned], "the tuft put by hand, as it was");
        assert!(stale(&ed).is_empty(), "the tufts round it taken: {:?}", stale(&ed));
    }

    /// A Dig moves no detail record farther than the window it lays again: the cells sharing a
    /// point with the dug one (their slots are beside one that went, so dirty) and `RADIUS`
    /// hops round those. Every record beyond is saved byte for byte as it was (the auto-detail
    /// design, finding 26).
    #[test]
    fn a_dig_leaves_the_detail_beyond_its_window_as_it_was() {
        let mut ed = editor();
        // half cells: the dug cell is 8..=10, its neighbours' cells reach 6..=12, and each hop
        // of the window is one cell more
        let reach = 2 + 2 * world::detail_layer::RADIUS as i32;
        let outside = |ed: &MapEditor| -> Vec<String> { ed.map.records().0.modules.iter().filter(|p| p.at.iter().any(|&h| !(8 - reach..=10 + reach).contains(&h))).map(content::to_text).collect() };
        let was = outside(&ed);
        assert!(was.len() > 20, "records outside the window to compare: {}", was.len());
        let all = detail(&ed);
        dig_click(&mut ed, (4, 4));
        assert_eq!(ed.map.level_at(4, 4), Some(0), "lowered: {}", ed.status);
        assert_ne!(detail(&ed), all, "the detail round the pit laid again");
        assert_eq!(outside(&ed), was, "the records beyond the window moved");
    }

    /// With detail off, a Ground stroke lays no detail and says so; switched on again, the
    /// detail round what the stroke changed is laid in one undo step.
    #[test]
    fn detail_off_a_ground_stroke_lays_none_till_it_is_on_again() {
        let mut ed = editor();
        ed.solve_command("off,detail");
        let all = detail(&ed);
        ed.terrain = "dirt".into();
        ed.set_level = false;
        ground_stroke(&mut ed, &[(3, 4), (6, 4)]);
        assert_eq!(ed.map.terrain_at(4, 4), Some("dirt"), "the row painted");
        assert_eq!(ed.undo.len(), 1, "one undo step");
        assert_eq!(detail(&ed), all, "no detail laid or taken");
        assert!(!stale(&ed).is_empty(), "the tufts on the dirt wait");
        assert!(ed.status.ends_with("; detail is off, so none was laid"), "{}", ed.status);
        ed.solve_command("on,detail");
        assert_eq!(ed.undo.len(), 2, "switching it on is one undo step");
        assert!(stale(&ed).is_empty(), "tufts left on the dirt: {:?}\n{}", stale(&ed), ed.status);
        let before = world::auto_detail::slots(&ed.map, &ed.content);
        let again = world::detail_layer::relay(&mut ed.map, &ed.content, &before).unwrap();
        assert_eq!((again.put, again.taken, again.unlaid.len()), (0, 0, 0), "nothing left to lay");
    }

    /// Undo after a building is placed puts the map back as it was saved, byte for byte: the
    /// building gone and the tufts it took laid again.
    #[test]
    fn undo_after_a_building_placed_restores_the_map_text() {
        let mut ed = editor();
        let was = content::to_text(&ed.map.records().0);
        ed.start_building(None);
        ed.draft.as_mut().unwrap().cells = (0..3).flat_map(|x| (0..2).map(move |z| (3 + x, 4 + z))).collect();
        ed.open_design();
        ed.confirm_building();
        assert_eq!(ed.map.buildings.len(), 1, "{}", ed.status);
        assert_ne!(content::to_text(&ed.map.records().0), was, "the building and its detail changed the map");
        ed.undo();
        assert!(ed.map.buildings.is_empty());
        assert!(ed.undo.is_empty(), "the one undo step taken");
        assert_eq!(content::to_text(&ed.map.records().0), was, "the map back as it was");
    }
}
