//! What the editor says about the map's solves (decision D2, docs/research/wfc-feedback-and-harness.md),
//! shared by the Blocks and Strokes tools: the failed solves said in words (`SolveReport`, the
//! newest first, their culprit ringed on the map), the places whose laid piece doesn't fit
//! marked unsolved again from the map itself on opening it, an undo or a redo (`unfit`), the
//! three layers' solves switched off and on (volumes, curves, detail: the editor's, not saved),
//! and the pieces put by hand (`by_hand`), which every solve round them leaves as they are.

use content::{Level, ModuleLayer, ModulePut};
use glam::Vec3;
use render::scene::{Shape, ShapeKind};
use world::auto_detail::{self, Slot};
use world::curves::{self, Cell};
use world::solve_report::{Place, SolveReport};
use world::stroke_layer::{self, Report};
use world::volume::window;
use world::{detail_layer, WorldMap};

use super::floors::UNSOLVED;
use super::stroke_edit::report_cells;
use super::{hint, mark, section, warn, MapEditor};

/// How many failed solves the panel keeps.
pub(super) const KEPT: usize = 3;

/// The culprit's ring on the map.
const CULPRIT: [f32; 4] = [1.0, 0.85, 0.2, 0.9];
/// A piece put by hand's mark.
const PINNED: [f32; 4] = [0.55, 0.75, 1.0, 0.8];

/// A layer the editor solves.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Layer {
    Volumes,
    Curves,
    Detail,
}

impl Layer {
    pub const ALL: [Layer; 3] = [Layer::Volumes, Layer::Curves, Layer::Detail];

    /// Its name, as the panel, the status line and the checks say it.
    pub fn name(self) -> &'static str {
        match self {
            Layer::Volumes => "volumes",
            Layer::Curves => "curves",
            Layer::Detail => "detail",
        }
    }

    fn of(name: &str) -> Option<Layer> {
        Layer::ALL.into_iter().find(|l| l.name() == name)
    }

    /// Whether a report is of this layer (a stroke style's are the curves').
    fn says(self, r: &SolveReport) -> bool {
        match self {
            Layer::Volumes => r.layer == window::LAYER,
            Layer::Detail => r.layer == ModuleLayer::Detail.name(),
            Layer::Curves => r.layer != window::LAYER && r.layer != ModuleLayer::Detail.name(),
        }
    }
}

/// The editor's solve feedback: none of it is saved.
#[derive(Default)]
pub(super) struct Solve {
    /// the layers switched off (their solve skipped: edits are made, their places marked)
    off: [bool; 3],
    /// the last solves that failed, said: the newest first, `KEPT` at most
    pub reports: Vec<SolveReport>,
    /// the detail slots as they were before the first edit made with detail off: what it's laid
    /// round again when switched back on
    detail_before: Option<Vec<Slot>>,
}

impl Solve {
    pub fn is_on(&self, l: Layer) -> bool {
        !self.off[l as usize]
    }

    /// Another map opened: what was said of the one before goes (the switches stay).
    pub fn forget_map(&mut self) {
        self.reports.clear();
        self.detail_before = None;
    }
}

/// Where a report's place is drawn: a volume node on the corner of its four cells, between its
/// two slabs; a stroke's cell in its middle, on the ground; a detail slot on its half cell.
fn place_center(map: &WorldMap, lh: f32, p: &Place) -> Vec3 {
    let (x, z) = if p.half { (p.at[0] as f32 / 2.0, p.at[1] as f32 / 2.0) } else if p.slab.is_some() { (p.at[0] as f32, p.at[1] as f32) } else { (p.at[0] as f32 + 0.5, p.at[1] as f32 + 0.5) };
    let y = match p.slab {
        Some(s) => (s as f32 + 1.0) * lh,
        None => map.level_at(x.floor() as i32, z.floor() as i32).filter(|&l| l != content::ABYSS).unwrap_or(0) as f32 * lh,
    };
    Vec3::new(x, y + 0.08, z)
}

impl MapEditor {
    /// A failed solve said: kept first, an equal one not twice.
    pub(super) fn said(&mut self, r: SolveReport) {
        self.solve.reports.retain(|o| *o != r);
        self.solve.reports.insert(0, r);
        self.solve.reports.truncate(KEPT);
    }

    /// A layer laid again with nothing left over: its reports go.
    pub(super) fn solved(&mut self, l: Layer) {
        self.solve.reports.retain(|r| !l.says(r));
    }

    /// The places whose laid piece doesn't fit marked unsolved again, from the map alone (the
    /// volume nodes, the stroke cells), and the reports of what came before forgotten: after
    /// opening a map, an undo or a redo.
    pub(super) fn mark_unfit(&mut self) {
        self.solve.reports.clear();
        self.blocks.unsolved.clear();
        self.blocks.last.clear();
        self.strokes.marks.clear();
        if self.play {
            return;
        }
        if !self.map.blocks.is_empty() || self.map.modules.iter().any(|p| p.layer == ModuleLayer::Volume) {
            if let Ok(kit) = self.block_kit() {
                self.blocks.unsolved = window::unfit(&self.map, &kit).unwrap_or_default();
            }
        }
        for style in self.stroke_layer_styles() {
            match stroke_layer::unfit(&self.map, &self.content, &style) {
                Ok(cells) if cells.is_empty() => {}
                Ok(cells) => {
                    let n = cells.len();
                    let said = format!("{n} cell{} of the {style} whose piece doesn't fit its strokes: laid when the curves are solved again", if n == 1 { "" } else { "s" });
                    self.strokes.marks.insert(style, (said, cells));
                }
                Err(report) => {
                    let cells = report_cells(&report);
                    self.strokes.marks.insert(style, (report.to_string(), cells));
                }
            }
        }
    }

    /// The stroke styles the map has strokes or pieces of.
    pub(super) fn stroke_layer_styles(&self) -> Vec<String> {
        let mut out: Vec<String> = curves::by_style(&self.map.strokes).into_keys().map(str::to_string).collect();
        for p in self.map.modules.iter().filter(|p| p.layer == ModuleLayer::Stroke) {
            if let Some(m) = self.content.modules.get(&p.module) {
                out.push(m.style.clone());
            }
        }
        out.sort();
        out.dedup();
        out
    }

    /// A stroke style's pieces laid again round `cells` as the Strokes tool lays them: on a
    /// report, the old ones stay, the report's cells are marked and the report said. The
    /// report's text, if any.
    pub(super) fn relay_style(&mut self, style: &str, cells: &[Cell]) -> Option<String> {
        match stroke_layer::relay(&self.map, &self.content, style, cells) {
            Ok(laid) => {
                self.map.modules = laid.modules;
                self.strokes.marks.remove(style);
                self.solve.reports.retain(|r| r.layer != style);
                None
            }
            Err(report) => {
                if let Report::Unsolved { report: r, .. } = &report {
                    self.said((**r).clone());
                }
                self.strokes.marks.insert(style.to_string(), (report.to_string(), report_cells(&report)));
                Some(report.to_string())
            }
        }
    }

    /// Detail switched off: the slots before the edit being made are kept (the first time) for
    /// when it's switched on again.
    pub(super) fn detail_skipped(&mut self) {
        if self.solve.detail_before.is_none() {
            if let Some(was) = self.undo.last() {
                self.solve.detail_before = Some(auto_detail::slots(was, &self.content));
            }
        }
    }

    /// A layer's solve switched on or off. Off, the edits go on but its pieces aren't laid
    /// (their places are marked); on again, what was left is laid in one undo step (none when
    /// nothing changed).
    pub(super) fn set_layer(&mut self, l: Layer, on: bool) {
        if self.solve.is_on(l) == on {
            return;
        }
        self.solve.off[l as usize] = !on;
        if !on {
            self.status = format!("Solve: {} off: edits don't lay their pieces till it's on again", l.name());
            return;
        }
        let was_dirty = self.dirty;
        self.checkpoint();
        match l {
            Layer::Volumes if self.map.blocks.is_empty() && !self.map.modules.iter().any(|p| p.layer == ModuleLayer::Volume) => self.status = "Solve: volumes on".into(),
            Layer::Volumes => self.relay_blocks(&[], "volumes on"),
            Layer::Curves => {
                let mut said = vec![];
                for style in self.stroke_layer_styles() {
                    let cells = stroke_layer::unfit(&self.map, &self.content, &style).unwrap_or_default();
                    if let Some(s) = self.relay_style(&style, &cells) {
                        said.push(s);
                    }
                }
                if let Some(s) = self.relay_detail() {
                    said.push(s.trim_start_matches("; ").to_string());
                }
                self.status = match said.is_empty() {
                    true => "Solve: curves on, their pieces laid".into(),
                    false => format!("Solve: curves on; {}", said.join("; ")),
                };
            }
            Layer::Detail => {
                let before = self.solve.detail_before.take();
                self.status = match before.map(|b| detail_layer::relay(&mut self.map, &self.content, &b)) {
                    None => "Solve: detail on".into(),
                    Some(Ok(r)) => {
                        let n = r.unlaid.len();
                        for u in r.unlaid {
                            self.said(u.report);
                        }
                        match n {
                            0 => {
                                self.solved(Layer::Detail);
                                format!("Solve: detail on, {} piece{} laid", r.put, if r.put == 1 { "" } else { "s" })
                            }
                            n => format!("Solve: detail on; detail round {n} place{} can't be laid, the old pieces stay", if n == 1 { "" } else { "s" }),
                        }
                    }
                    Some(Err(e)) => format!("Solve: detail on, none laid: {e}"),
                };
            }
        }
        // nothing laid: no undo step
        if self.undo.last().is_some_and(|m| m.modules == self.map.modules && m.wfc == self.map.wfc) {
            self.undo.pop();
            self.dirty = was_dirty;
        }
        self.everything_changed();
    }

    /// The pieces put by hand (`by_hand`) of a layer at these places set or cleared; how many
    /// changed. Not an undo step of its own: the caller's.
    pub(super) fn pin_pieces(&mut self, layer: ModuleLayer, at: &[(i32, i32, Option<Level>)], pin: bool) -> usize {
        let mut n = 0;
        for p in self.map.modules.iter_mut().filter(|p| p.layer == layer) {
            if p.by_hand != pin && at.iter().any(|&(x, z, s)| p.at == [x, z] && s.is_none_or(|s| s == p.slab)) {
                p.by_hand = pin;
                n += 1;
            }
        }
        n
    }

    /// The Solve section, under the Blocks and Strokes panels: the layers' switches, the failed
    /// solves said, and what's pinned.
    pub(super) fn solve_panel(&mut self, ui: &mut egui::Ui) {
        section(ui, "Solve");
        ui.horizontal(|ui| {
            for l in Layer::ALL {
                let mut on = self.solve.is_on(l);
                let r = ui.checkbox(&mut on, l.name()).on_hover_text(format!("Lay the {} pieces after each edit (off: the edit is made, its places are marked; on again lays them)", l.name()));
                mark(&format!("uiSolve_{}", l.name()), &r);
                if r.changed() {
                    self.set_layer(l, on);
                }
            }
        });
        for r in self.solve.reports.clone() {
            warn(ui, &r.to_string());
        }
        let pinned = self.map.modules.iter().filter(|p| p.by_hand).count();
        if pinned > 0 {
            hint(ui, &format!("{pinned} piece{} put by hand (marked in blue): every solve round them leaves them as they are, unless their own blocks or stroke change.", if pinned == 1 { "" } else { "s" }));
        }
    }

    /// The culprits of the failed solves ringed, the detail places they name marked, and the
    /// pieces put by hand of `layer`.
    pub(super) fn solve_shapes(&self, layer: ModuleLayer, overlays: &mut Vec<Shape>) {
        let lh = self.level_height;
        for r in &self.solve.reports {
            if let Some(c) = &r.culprit {
                overlays.push(Shape { kind: ShapeKind::Ring { inner: 0.32, outer: 0.44 }, center: place_center(&self.map, lh, c), color: CULPRIT, additive: false });
            }
            // (the volume and stroke places are the tools' marks already)
            if Layer::Detail.says(r) {
                for p in &r.cells {
                    overlays.push(Shape { kind: ShapeKind::Rect { width: 0.3, depth: 0.3 }, center: place_center(&self.map, lh, p), color: UNSOLVED, additive: false });
                }
            }
        }
        for p in self.map.modules.iter().filter(|p| p.by_hand && p.layer == layer) {
            let place = match layer {
                ModuleLayer::Volume => Place::node(p.at[0], p.at[1], p.slab),
                _ => Place::cell(p.at[0], p.at[1]),
            };
            overlays.push(Shape { kind: ShapeKind::Rect { width: 0.2, depth: 0.2 }, center: place_center(&self.map, lh, &place) + Vec3::Y * 0.02, color: PINNED, additive: false });
        }
    }

    /// What the checks read: the layers off ("volumes,detail"), the failed solves said (" | "),
    /// their culprits ("x,z[,s];…") and the pieces put by hand ("layer:x,z,s;…").
    pub(super) fn solve_hooks(&self) {
        let off: Vec<&str> = Layer::ALL.into_iter().filter(|&l| !self.solve.is_on(l)).map(Layer::name).collect();
        crate::platform::set_hook("solveoff", &off.join(","));
        crate::platform::set_hook("solvereport", &self.solve.reports.iter().map(|r| r.to_string()).collect::<Vec<_>>().join(" | "));
        let culprit = |p: &Place| match p.slab {
            Some(s) => format!("{},{},{s}", p.at[0], p.at[1]),
            None => format!("{},{}", p.at[0], p.at[1]),
        };
        crate::platform::set_hook("solveculprit", &self.solve.reports.iter().filter_map(|r| r.culprit.as_ref().map(culprit)).collect::<Vec<_>>().join(";"));
        let pinned = |p: &ModulePut| format!("{}:{},{},{}", p.layer.name(), p.at[0], p.at[1], p.slab);
        crate::platform::set_hook("byhand", &self.map.modules.iter().filter(|p| p.by_hand).map(pinned).collect::<Vec<_>>().join(";"));
    }

    /// The checks' solve commands (`solve:`): `off,<layer>` and `on,<layer>` (volumes, curves,
    /// detail), `reroll` (the Blocks tool's Re-roll), `pin,x,z,s` and `unpin,x,z,s` (the volume
    /// pieces round a block, one undo step). None while playing: the game never solves.
    pub fn solve_command(&mut self, arg: &str) {
        if self.play {
            self.status = "Solve: not while playing".into();
            return;
        }
        let parts: Vec<&str> = arg.split(',').map(str::trim).collect();
        let nums: Vec<i32> = parts.iter().skip(1).filter_map(|n| n.parse().ok()).collect();
        match (parts[0], parts.get(1).and_then(|n| Layer::of(n))) {
            ("off", Some(l)) => self.set_layer(l, false),
            ("on", Some(l)) => self.set_layer(l, true),
            ("reroll", _) => self.reroll_blocks(),
            (verb @ ("pin" | "unpin"), _) if nums.len() == 3 => match Level::try_from(nums[2]) {
                Ok(s) => {
                    self.pin_blocks(&[(nums[0], nums[1], s)], verb == "pin");
                }
                Err(_) => self.status = format!("Solve: no level {}", nums[2]),
            },
            _ => self.status = format!("Solve: no such command \"{arg}\""),
        }
    }
}
