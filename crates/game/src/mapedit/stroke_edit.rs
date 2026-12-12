//! A stroke drawn, changed or deleted in the map editor, as one undo step: its ground (a path's
//! terrain, a river's bed and water: `WorldMap::add_stroke` and the others, through the dig
//! code) and its pieces laid again round it (`stroke_layer::relay`) both come after one
//! `checkpoint`, so Ctrl+Z takes the whole of it back. Laid again: the stroke's own style round
//! its cells as it was and as it is, and every other style whose strokes go through the cells
//! it changed (its footprint), round those. A stroke whose ground is refused changes nothing
//! and leaves no undo step; one whose pieces can't be laid keeps its ground and the pieces laid
//! before (design decision D2): the status and the Strokes panel say why, and the cells the
//! report names are marked till that style is laid again.

use std::collections::{BTreeMap, BTreeSet};

use content::{ModuleLayer, Stroke, Wfc};
use world::curves::{self, Cell};
use world::stroke_ground::footprint;
use world::stroke_layer::{self, Report};

use super::MapEditor;

/// The stroke layer's seed on a map that had none (as the volume layer's first).
const FIRST_SEED: u32 = 1;

/// The cells a report names, to mark: the window that couldn't be laid, the two ends of a gap,
/// the cell with no piece...
pub(super) fn report_cells(r: &Report) -> Vec<Cell> {
    match r {
        Report::Unsolved { cells, .. } => cells.clone(),
        Report::Gap { near: (a, b), .. } | Report::Cliff { at: a, to: b, .. } => vec![*a, *b],
        Report::NoPiece { at, .. } | Report::Shared { at, .. } => vec![*at],
        Report::Anchor { .. } | Report::Build { .. } => vec![],
    }
}

/// What's done to the map's strokes.
pub(super) enum StrokeEdit {
    Draw(Stroke),
    /// stroke `i` becomes this one (a point moved, its width)
    Change(usize, Stroke),
    Delete(usize),
}

impl MapEditor {
    /// Does a stroke edit as one undo step: whether it went (else the status says why and
    /// nothing changed).
    pub(super) fn edit_stroke(&mut self, edit: StrokeEdit) -> bool {
        let was = match &edit {
            StrokeEdit::Draw(_) => None,
            StrokeEdit::Change(i, _) | StrokeEdit::Delete(i) => match self.map.strokes.get(*i) {
                Some(s) => Some(s.clone()),
                None => return false,
            },
        };
        let (now, what) = match &edit {
            StrokeEdit::Draw(s) => (Some(s.clone()), "drawn"),
            StrokeEdit::Change(_, s) => (Some(s.clone()), "changed"),
            StrokeEdit::Delete(_) => (None, "deleted"),
        };
        let was_dirty = self.dirty;
        self.checkpoint();
        let done = match edit {
            StrokeEdit::Draw(s) => self.map.add_stroke(&self.content, s).map(drop),
            StrokeEdit::Change(i, s) => self.map.replace_stroke(&self.content, i, s),
            StrokeEdit::Delete(i) => self.map.remove_stroke(&self.content, i).map(drop),
        };
        if let Err(e) = done {
            self.undo.pop();
            self.dirty = was_dirty;
            self.status = format!("Stroke: {e}");
            return false;
        }
        // the layer's header (its seed and the solver's version) before anything is laid, as
        // the Blocks tool's: a map with strokes keeps one, and loses it with its last stroke
        let layer = ModuleLayer::Stroke.name();
        if !self.map.strokes.is_empty() {
            self.map.wfc.entry(layer.to_string()).or_insert(Wfc { seed: FIRST_SEED, v: content::WFC_VERSION }).v = content::WFC_VERSION;
        }
        // each style's pieces laid again round the cells of the stroke as it was and as it is,
        // and the other styles' round the ground it changed
        let mut edits: BTreeMap<String, Vec<Cell>> = BTreeMap::new();
        let mut ground: BTreeSet<Cell> = BTreeSet::new();
        for s in was.iter().chain(&now) {
            edits.entry(s.style.clone()).or_default().extend(curves::chain(&s.points));
            ground.extend(footprint(s, (self.map.width, self.map.height)));
        }
        for (style, (_, chains)) in curves::by_style(&self.map.strokes) {
            let crossed: Vec<Cell> = ground.iter().copied().filter(|&c| chains.node(c).is_some()).collect();
            if !crossed.is_empty() {
                edits.entry(style.to_string()).or_default().extend(crossed);
            }
        }
        let mut said = vec![];
        for (style, cells) in edits {
            match stroke_layer::relay(&self.map, &self.content, &style, &cells) {
                Ok(modules) => {
                    self.map.modules = modules;
                    self.strokes.marks.remove(&style);
                }
                Err(report) => {
                    said.push(report.to_string());
                    self.strokes.marks.insert(style, (report.to_string(), report_cells(&report)));
                }
            }
        }
        if self.map.strokes.is_empty() && !self.map.modules.iter().any(|p| p.layer == ModuleLayer::Stroke) {
            self.map.wfc.remove(layer);
        }
        // the detail round what the stroke changed, in the same undo step
        if let Some(e) = self.relay_detail() {
            said.push(e.trim_start_matches("; ").to_string());
        }
        self.everything_changed();
        let style = now.as_ref().or(was.as_ref()).map_or("", |s| s.style.as_str());
        self.status = match said.is_empty() {
            true => format!("Stroke: a {style} {what}"),
            false => format!("Stroke: a {style} {what}, its ground laid; {}", said.join("; ")),
        };
        true
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;
    use std::sync::Arc;

    use content::{ModuleLayer, Wfc};

    use super::*;

    /// The game's own content (its stroke styles, terrains and stroke pieces) and a field of
    /// grass two levels up, the Abyss in its corner.
    fn editor() -> MapEditor {
        let c = content::disk::load(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."));
        let root = std::env::temp_dir().join("battle-frontier-strokes");
        let mut ed = MapEditor::new(Arc::new(c), None, crate::platform::Files::new(root.to_str().unwrap()));
        let mut map = world::WorldMap::new("field", "Field", 16, 12, "grass");
        map.level.iter_mut().for_each(|l| *l = 2);
        map.level[0] = content::ABYSS;
        map.wfc.insert("stroke".into(), Wfc { seed: 3, v: 1 });
        ed.map = map;
        ed
    }

    fn stroke(style: &str, points: &[[i32; 2]]) -> Stroke {
        Stroke { style: style.into(), points: points.to_vec(), width: 1, ..Default::default() }
    }

    /// The map as saved and as held.
    fn snap(m: &world::WorldMap) -> String {
        let (header, chunks) = m.records();
        format!("{}{chunks:?}{:?}{:?}{:?}{:?}{:?}", content::to_text(&header), m.terrains, m.terrain, m.level, m.voids, m.under)
    }

    fn pieces(ed: &MapEditor) -> usize {
        ed.map.modules.iter().filter(|p| p.layer == ModuleLayer::Stroke).count()
    }

    /// Drawing, changing and deleting a stroke each lay its ground and its pieces in one undo
    /// step; Ctrl+Z takes each back whole (ground, what's kept under it, strokes and pieces)
    /// and Ctrl+Y brings it again.
    #[test]
    fn a_stroke_edit_is_one_undo_step() {
        let mut ed = editor();
        let mut steps = vec![snap(&ed.map)];
        assert!(ed.edit_stroke(StrokeEdit::Draw(stroke("path", &[[3, 5], [17, 5], [17, 15]]))), "{}", ed.status);
        assert_eq!((ed.map.terrain_at(4, 2), pieces(&ed)), (Some("dirt"), 13), "{}", ed.status);
        steps.push(snap(&ed.map));
        assert!(ed.edit_stroke(StrokeEdit::Draw(stroke("river", &[[3, 21], [29, 21]]))), "{}", ed.status);
        assert_eq!((ed.map.terrain_at(5, 10), pieces(&ed)), (Some("water"), 13), "{}", ed.status);
        steps.push(snap(&ed.map));
        assert!(ed.edit_stroke(StrokeEdit::Change(0, stroke("path", &[[3, 5], [25, 5]]))), "{}", ed.status);
        assert_eq!((ed.map.terrain_at(8, 4), ed.map.terrain_at(11, 2), pieces(&ed)), (Some("grass"), Some("dirt"), 12), "{}", ed.status);
        steps.push(snap(&ed.map));
        assert!(ed.edit_stroke(StrokeEdit::Delete(1)), "{}", ed.status);
        assert_eq!(ed.map.terrain_at(5, 10), Some("grass"));
        steps.push(snap(&ed.map));
        assert_eq!(ed.undo.len(), 4, "one step an edit");
        for k in (0..4).rev() {
            ed.undo();
            assert_eq!(snap(&ed.map), steps[k], "undone to step {k}");
        }
        assert_eq!(pieces(&ed), 0);
        for (k, step) in steps.iter().enumerate().skip(1) {
            ed.redo();
            assert_eq!(&snap(&ed.map), step, "redone to step {k}");
        }
    }

    /// A map that had no stroke header gets one with its first stroke, so the map the tool saves
    /// passes the content check; its last stroke deleted, the header goes too (the check
    /// refuses a header with nothing laid).
    #[test]
    fn a_map_saved_from_the_tool_passes_the_content_check() {
        let mut ed = editor();
        ed.map.wfc.clear();
        let problems = |ed: &MapEditor| {
            let (header, chunks) = ed.map.records();
            assert!(chunks.is_empty());
            let mut c = (*ed.content).clone();
            c.maps.put(header, content::Space::Content);
            c.validate().into_iter().filter(|p| p.starts_with("maps/field")).collect::<Vec<_>>()
        };
        for s in [stroke("path", &[[3, 5], [17, 5], [17, 15]]), stroke("fence", &[[3, 19], [27, 19]]), stroke("river", &[[25, 1], [25, 13]])] {
            assert!(ed.edit_stroke(StrokeEdit::Draw(s)), "{}", ed.status);
        }
        assert_eq!(ed.map.wfc.get("stroke"), Some(&Wfc { seed: FIRST_SEED, v: content::WFC_VERSION }));
        assert!(pieces(&ed) > 0);
        assert_eq!(problems(&ed), Vec::<String>::new());
        // the same strokes on a fresh map lay the same pieces: the header's seed is the first
        let laid = ed.map.modules.clone();
        let mut again = editor();
        again.map.wfc.clear();
        for s in ed.map.strokes.clone() {
            assert!(again.edit_stroke(StrokeEdit::Draw(s)));
        }
        assert_eq!(again.map.modules, laid);
        // a seed the map had stays
        let mut seeded = editor();
        assert!(seeded.edit_stroke(StrokeEdit::Draw(stroke("path", &[[3, 5], [17, 5]]))));
        assert_eq!(seeded.map.wfc["stroke"].seed, 3);
        // every stroke deleted: no pieces, no header, still clean
        while !ed.map.strokes.is_empty() {
            assert!(ed.edit_stroke(StrokeEdit::Delete(0)), "{}", ed.status);
        }
        assert!(ed.map.wfc.is_empty() && pieces(&ed) == 0);
        assert_eq!(problems(&ed), Vec::<String>::new());
        // and undo brings the header back with the stroke
        ed.undo();
        assert!(ed.map.wfc.contains_key("stroke"));
        assert_eq!(problems(&ed), Vec::<String>::new());
    }

    /// A stroke whose ground is refused changes nothing, leaves no undo step and says why.
    #[test]
    fn a_refused_stroke_leaves_no_undo_step() {
        let mut ed = editor();
        assert!(ed.edit_stroke(StrokeEdit::Draw(stroke("path", &[[3, 5], [17, 5]]))));
        let was = snap(&ed.map);
        ed.dirty = false;
        assert!(!ed.edit_stroke(StrokeEdit::Draw(stroke("river", &[[1, 1], [1, 9]]))));
        assert_eq!((snap(&ed.map), ed.undo.len(), ed.dirty), (was.clone(), 1, false));
        assert!(ed.status.contains("can't go on 0, 0"), "{}", ed.status);
        assert!(!ed.edit_stroke(StrokeEdit::Delete(5)));
        assert_eq!((snap(&ed.map), ed.undo.len()), (was, 1));
    }
}
