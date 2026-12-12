//! The auto-detail layer in the editor (`world::detail_layer`): the Blocks tool and the stroke
//! edits lay the detail round what they changed again in their own undo step (`relay_detail`),
//! and Re-roll detail lays every detail piece and railing again from a new detail seed, one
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
