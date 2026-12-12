//! The auto-detail layer in the editor (`world::detail_layer`): the Blocks tool and the stroke
//! edits lay the detail round what they changed again in their own undo step (`relay_detail`),
//! and Re-roll detail lays every detail piece and railing again from a new detail seed, one
//! undo step that moves no block, stroke or wall.

use world::auto_detail;
use world::detail_layer;

use super::{mark, MapEditor};

impl MapEditor {
    /// The detail round what changed since the last undo step was taken (the map as it was
    /// then against the map as it is) laid again: what to add to the status line, if anything
    /// couldn't be laid.
    pub(super) fn relay_detail(&mut self) -> Option<String> {
        let before = auto_detail::slots(self.undo.last()?, &self.content);
        match detail_layer::relay(&mut self.map, &self.content, &before) {
            Ok(r) if r.unlaid.is_empty() => None,
            Ok(r) => Some(format!("; detail round {} place{} can't be laid, the old pieces stay (Re-roll detail tries another seed)", r.unlaid.len(), if r.unlaid.len() == 1 { "" } else { "s" })),
            Err(e) => Some(format!("; no detail laid ({e:?})")),
        }
    }

    /// Re-roll detail: the detail seed goes up by one and every detail piece and railing is
    /// laid again from it; one undo step.
    pub(super) fn reroll_detail(&mut self) {
        self.checkpoint();
        match detail_layer::reroll(&mut self.map, &self.content) {
            Ok((laid, baked)) => {
                let seed = self.map.detail_seed();
                let stuck = laid.unlaid.len() + baked.failed.len();
                self.status = match stuck {
                    0 => format!("Detail: re-rolled (seed {seed})"),
                    n => format!("Detail: re-rolled (seed {seed}); {n} part{} couldn't be laid and keep their old pieces", if n == 1 { "" } else { "s" }),
                };
            }
            Err(e) => self.status = format!("Detail: not re-rolled ({e:?})"),
        }
        self.everything_changed();
    }

    /// The Re-roll detail button, under the tools whose edits lay detail.
    pub(super) fn detail_reroll_button(&mut self, ui: &mut egui::Ui) {
        let r = ui.button("Re-roll detail").on_hover_text("Lay every detail piece and railing again with another seed; blocks, strokes and walls stay (one undo step)");
        mark("uiDetailReroll", &r);
        if r.clicked() {
            self.reroll_detail();
        }
    }
}
