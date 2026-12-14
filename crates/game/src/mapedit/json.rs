//! The JSON panel: the files the map being edited is saved as, word for word as Save writes
//! them (`content::to_text`), to read, copy and edit: the map's record (`maps/<id>.json`),
//! each chunk square of a chunked map (`maps/<id>/<x>_<z>.json`, the blank ones left out as
//! Save leaves them) and the world the map belongs to (`worlds/<id>.json`). One file at a
//! time in the box (a chunk square runs to tens of kilobytes), made again when the map
//! changes. Apply (Ctrl+Enter) reads the text back: a map's file becomes the map, one Undo
//! step, as any other edit; the world becomes the world's draft, to be saved. Text that
//! can't be read, that the content check finds a new problem in, or that changes an id is
//! refused and the map stays as it was. The objects and arrays that span several lines fold
//! to one line each (an arrow in the gutter, Fold all, Unfold all; `fold.rs`): the panel
//! keeps the whole text, the box shows it folded, and what's typed is read back into the
//! whole text as long as no folded line was touched.

use std::collections::BTreeSet;

use content::{Chunk, Map, Space, World};
use egui::RichText;

use super::{hint, mark, warn, MapEditor};

pub(super) mod fold;

/// Which of the map's files the panel shows.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub(super) enum Pick {
    /// the map's own record
    #[default]
    Map,
    /// one chunk square, by its place in the chunk grid
    Chunk(i32, i32),
    /// the world the map is a piece of
    World,
}

/// How often the text is made again while the map goes on changing (a drag, a brush held
/// down), seconds.
const REFRESH_S: f64 = 0.3;

/// The gutter's width, where the fold arrows go, in points.
const GUTTER: f32 = 14.0;

/// How many gutter arrows get a mark for the checks (the first ones shown).
const MARKED_ARROWS: usize = 12;

#[derive(Default)]
pub(super) struct Json {
    pub open: bool,
    pub pick: Pick,
    /// the file shown: its path (from the project's root) and its text as it was made
    shown: Option<(String, String)>,
    /// the whole text: `shown`'s until it's typed into (what Apply and Copy read)
    text: String,
    /// the box's text: `text` with the folded spans as one line each, as it's typed into
    view: String,
    /// the spans folded, by path; kept for the file shown, dropped when another is picked
    folds: BTreeSet<String>,
    /// the gutter's arrows, for the box's lines
    arrows: Vec<fold::Arrow>,
    /// the spans the box shows folded, with their lines: what the box is read back with
    blocks: Vec<fold::Block>,
    /// how many spans the box shows folded
    folded: usize,
    /// the box's text can't be read back (a folded line was changed): `text` is as it was
    /// before, and Apply waits
    broken: bool,
    /// why the last Apply, or the last reading back of the box, was refused
    error: Option<String>,
    /// the map changed under text typed and not applied (kept, Reload to see the change)
    stale: bool,
    /// what it was made from (the map, its undo and redo stacks, the dirty flag), and when
    key: (String, usize, usize, bool),
    made_at: f64,
}

/// A file of the map's: where it goes from the project's root, and what it holds.
pub(super) struct File {
    pub pick: Pick,
    pub path: String,
    pub text: String,
}

impl File {
    /// How the picker names it.
    pub fn label(&self) -> String {
        match self.pick {
            Pick::Map => "Map record".to_string(),
            Pick::Chunk(x, z) => format!("Chunk {x},{z}"),
            Pick::World => "World".to_string(),
        }
    }
}

impl MapEditor {
    /// Every file the map is saved as, as Save would write it now: its record, each chunk
    /// square that isn't blank (a chunked map), and its world when it is in one. Everything
    /// goes to `content/`, as Save does.
    pub(super) fn json_files(&self) -> Vec<File> {
        let dir = Space::Content.dir();
        let (record, chunks) = self.map.records();
        let mut out = vec![File {
            pick: Pick::Map,
            path: format!("{dir}/data/maps/{}.json", record.id),
            text: content::to_text(&record),
        }];
        if record.chunked() {
            for c in chunks.iter().filter(|c| !c.is_blank()) {
                out.push(File {
                    pick: Pick::Chunk(c.chunk[0], c.chunk[1]),
                    path: format!("{dir}/{}", Chunk::path(&record.id, c.chunk[0], c.chunk[1])),
                    text: content::to_text(c),
                });
            }
        }
        if let Some(w) = self.world_record() {
            out.push(File {
                pick: Pick::World,
                path: format!("{dir}/data/worlds/{}.json", w.id),
                text: content::to_text(&w),
            });
        }
        out
    }

    /// The file picked, as Save would write it now (the map's record when the pick is gone:
    /// a chunk square gone blank, a map that left its world).
    pub(super) fn json_file(&self) -> File {
        let mut files = self.json_files();
        let at = files
            .iter()
            .position(|f| f.pick == self.json.pick)
            .unwrap_or(0);
        files.swap_remove(at)
    }

    /// The box holds text typed and not applied.
    pub(super) fn json_edited(&self) -> bool {
        self.json
            .shown
            .as_ref()
            .is_some_and(|(_, t)| *t != self.json.text)
    }

    /// The picked file made again, as Save would write it now, over whatever was typed. The
    /// folds stay.
    pub(super) fn json_reload(&mut self) {
        let f = self.json_file();
        self.json.pick = f.pick;
        self.json.text = f.text.clone();
        self.json.shown = Some((f.path, f.text));
        self.json.error = None;
        self.json.stale = false;
        self.json_refold();
    }

    /// Another of the map's files picked: its folds are its own, so the ones held are
    /// dropped, and the file is made on the next frame (what was typed is dropped too).
    pub(super) fn json_pick(&mut self, pick: Pick) {
        self.json.pick = pick;
        self.json.shown = None;
        self.json.folds.clear();
    }

    /// The box's text made again from the whole text and the folds (a fold toggled, the
    /// text made again); a box that couldn't be read back is whole again.
    pub(super) fn json_refold(&mut self) {
        let v = fold::view(&self.json.text, &self.json.folds);
        self.json.view = v.text;
        self.json.arrows = v.arrows;
        self.json.folded = v.folded;
        self.json.blocks = v.blocks;
        if self.json.broken {
            self.json.broken = false;
            self.json.error = None;
        }
    }

    /// The box typed into: read back into the whole text, the folded blocks put back in
    /// place of their lines as the box had them (never found again in the typing, which
    /// could have moved what's around them), the folds keyed to where the blocks now are,
    /// and the arrows made again. When a folded line was changed the whole text stays as it
    /// was, the panel says which, and Apply waits until the line is put back or the span
    /// unfolded.
    pub(super) fn json_typed(&mut self) {
        match fold::unshow(&self.json.view, &self.json.blocks) {
            Ok((text, starts)) => {
                let before = fold::spans(&self.json.text);
                self.json.folds =
                    fold::rekey(&self.json.folds, &before, &self.json.blocks, &starts, &text);
                self.json.text = text;
                let v = fold::view(&self.json.text, &self.json.folds);
                // (the same lines as typed, by construction; made sure of, since the box's
                // text is what the blocks are read back from next)
                if v.text != self.json.view {
                    self.json.view = v.text;
                }
                self.json.arrows = v.arrows;
                self.json.folded = v.folded;
                self.json.blocks = v.blocks;
                self.json.broken = false;
                self.json.error = None;
            }
            Err(e) => {
                self.json.broken = true;
                self.json.error = Some(e);
            }
        }
    }

    /// A span folded if it's open, open if it's folded.
    pub(super) fn json_toggle(&mut self, path: &str) {
        if !self.json.folds.remove(path) {
            self.json.folds.insert(path.to_string());
        }
        self.json_refold();
    }

    /// Every span folded but the file's own object (one line would say nothing).
    pub(super) fn json_fold_all(&mut self) {
        self.json.folds = fold::spans(&self.json.text)
            .into_iter()
            .map(|s| s.path)
            .filter(|p| !p.is_empty())
            .collect();
        self.json_refold();
    }

    pub(super) fn json_unfold_all(&mut self) {
        self.json.folds.clear();
        self.json_refold();
    }

    /// Reads the box's text back as the file picked (Apply). A map's record or square: the
    /// map rebuilt from it with the rest of its files as they are, one Undo step; the world:
    /// its draft. Refused, with the reason in `json.error` and nothing changed, when the
    /// text isn't the record's JSON (line and column), changes its id (or a square's place),
    /// or has a problem the content check finds that the file as it is hasn't.
    pub(super) fn json_apply(&mut self) {
        let Some((path, _)) = self.json.shown.clone() else {
            return;
        };
        // (the box holds a changed folded line: what it reads as isn't known)
        if self.json.broken {
            return;
        }
        match self.json_read(&self.json.text) {
            Ok(None) => {
                self.json.error = None;
                self.status = format!("Nothing to apply: {path} is as it was");
            }
            Ok(Some(Read::Map(map))) => {
                self.checkpoint();
                self.map = *map;
                self.map.know_doors(&self.content);
                self.keep_selection();
                self.everything_changed();
                self.dirty = true;
                self.json_reload();
                self.status = format!("Applied {path}");
            }
            Ok(Some(Read::World(w))) => {
                self.worlds.put_draft(w);
                self.json_reload();
                self.status = format!("Applied {path}: Save to keep the world");
            }
            // (the text stays as typed, to be put right)
            Err(e) => self.json.error = Some(e),
        }
    }

    /// What the text reads as, for the file picked: None when it's the file as it is.
    fn json_read(&self, text: &str) -> Result<Option<Read>, String> {
        let settings = self.content.world();
        let (record, mut chunks) = self.map.records();
        // a problem the check finds in the text that it doesn't in the file as it is (a map
        // already wrong somewhere can still be edited elsewhere)
        let new = |now: Vec<String>, was: Vec<String>| -> Result<(), String> {
            let new: Vec<String> = now.into_iter().filter(|p| !was.contains(p)).collect();
            if new.is_empty() {
                Ok(())
            } else {
                Err(new.join("\n"))
            }
        };
        let parse = |e: serde_json::Error| format!("Not applied, the JSON can't be read: {e}");
        match self.json.pick.clone() {
            Pick::Map => {
                let m: Map = serde_json::from_str(text).map_err(parse)?;
                if m.id != record.id {
                    return Err(format!("Not applied: the id is \"{}\", the map's is \"{}\". A map's id is its file's name: a new id would save a second map.", m.id, record.id));
                }
                if m.chunk != record.chunk {
                    return Err(format!("Not applied: \"chunk\" is {}, the map's is {}. Its squares are cut at {} cells; changing that here would scramble them.", m.chunk, record.chunk, record.chunk));
                }
                if content::to_text(&m) == content::to_text(&record) {
                    return Ok(None);
                }
                new(
                    self.content.check_map(&m, &settings),
                    self.content.check_map(&record, &settings),
                )
                .map_err(|e| format!("Not applied:\n{e}"))?;
                Ok(Some(Read::Map(Box::new(world::WorldMap::from_chunks(
                    &m, &chunks,
                )))))
            }
            Pick::Chunk(x, z) => {
                let c: Chunk = serde_json::from_str(text).map_err(parse)?;
                if c.map != record.id || c.chunk != [x, z] {
                    return Err(format!("Not applied: the square says it's {} {:?}, its file is {} [{x}, {z}]. A square's map and place are its file's name.", c.map, c.chunk, record.id));
                }
                let Some(at) = chunks.iter().position(|o| o.chunk == [x, z]) else {
                    return Err(format!(
                        "Not applied: the map has no square {x}, {z} any more: Reload"
                    ));
                };
                if c == chunks[at] {
                    return Ok(None);
                }
                let mut problems = square_shape(&record, &c);
                if problems.is_empty() {
                    if let Err(e) = new(
                        content::check_chunk(&record, &c, (x, z), &settings),
                        content::check_chunk(&record, &chunks[at], (x, z), &settings),
                    ) {
                        problems.push(e);
                    }
                }
                if !problems.is_empty() {
                    return Err(format!("Not applied:\n{}", problems.join("\n")));
                }
                chunks[at] = c;
                Ok(Some(Read::Map(Box::new(world::WorldMap::from_chunks(
                    &record, &chunks,
                )))))
            }
            Pick::World => {
                let w: World = serde_json::from_str(text).map_err(parse)?;
                let Some(was) = self.world_record() else {
                    return Err("Not applied: the map isn't in a world any more: Reload".into());
                };
                if w.id != was.id {
                    return Err(format!("Not applied: the id is \"{}\", the world's is \"{}\". A world's id is its file's name: a new id would save a second world.", w.id, was.id));
                }
                if w == was {
                    return Ok(None);
                }
                let size = |id: &str| {
                    if id == self.map.id {
                        Some((self.map.width as u16, self.map.height as u16))
                    } else {
                        self.content.maps.get(id).map(|m| (m.width, m.height))
                    }
                };
                let problems = |w: &World| {
                    w.problems(&size)
                        .into_iter()
                        .map(|p| format!("worlds/{}: {p}", w.id))
                        .collect()
                };
                new(problems(&w), problems(&was)).map_err(|e| format!("Not applied:\n{e}"))?;
                Ok(Some(Read::World(w)))
            }
        }
    }

    /// The panel: a picker over the map's files, the one picked with its path, Copy, Apply
    /// and Reload, and its text in a box to read, select and edit. The text is made again
    /// when the map changes (an edit, Undo, another map opened), and now and then while a
    /// change goes on, unless it's been typed into: then it's kept and the panel says the
    /// map changed. The file shown and its size are in a hook ("json": `<path>;<bytes>`), and
    /// why an Apply was refused in another ("jsonError", empty when it wasn't), for the checks.
    pub(super) fn json_panel(&mut self, ui: &mut egui::Ui) {
        let now = ui.input(|i| i.time);
        let key = (
            self.map.id.clone(),
            self.undo.len(),
            self.redo.len(),
            self.dirty,
        );
        if self.json.shown.is_none() {
            self.json_reload();
            self.json.key = key;
            self.json.made_at = now;
        } else if key != self.json.key || now - self.json.made_at >= REFRESH_S {
            self.json.key = key;
            self.json.made_at = now;
            // (a refused Apply leaves the text typed into, so its reason stays; so does a
            // box whose folded line was changed, until it's put right or unfolded)
            if !self.json_edited() && !self.json.broken {
                self.json_reload();
            } else if !self.json.stale {
                let f = self.json_file();
                self.json.stale = self
                    .json
                    .shown
                    .as_ref()
                    .is_some_and(|(p, t)| *p != f.path || *t != f.text);
            }
        }
        let files = self.json_files();
        let Some((path, made)) = self.json.shown.clone() else {
            return;
        };
        let edited = self.json_edited();
        let (mut picked, mut apply, mut reload) = (None, false, false);
        let (mut fold_all, mut unfold_all, mut toggled) = (false, false, None);
        ui.horizontal_wrapped(|ui| {
            let current = files
                .iter()
                .find(|f| f.pick == self.json.pick)
                .map(File::label)
                .unwrap_or_default();
            let combo = egui::ComboBox::from_id_salt("json-pick")
                .selected_text(current)
                .show_ui(ui, |ui| {
                    for f in &files {
                        let r = ui.selectable_label(f.pick == self.json.pick, f.label());
                        mark(
                            &format!("uiJsonPick_{}", f.label().replace([' ', ','], "_")),
                            &r,
                        );
                        if r.clicked() {
                            picked = Some(f.pick.clone());
                        }
                    }
                });
            mark(
                "uiJsonPicker",
                &combo.response.on_hover_text(
                    "Another of the map's files (what's typed and not applied is dropped)",
                ),
            );
            let copy = ui
                .button("Copy")
                .on_hover_text("The whole text to the clipboard");
            mark("uiJsonCopy", &copy);
            if copy.clicked() {
                ui.ctx().copy_text(self.json.text.clone());
                self.status = format!("Copied {path}");
            }
            let a = ui
                .add_enabled(
                    edited && !self.json.broken,
                    egui::Button::new(if edited { "Apply •" } else { "Apply" }),
                )
                .on_hover_text("Read the text back into the map (Ctrl+Enter); Undo takes it back");
            mark("uiJsonApply", &a);
            apply |= a.clicked();
            let r = ui
                .add_enabled(edited || self.json.stale, egui::Button::new("Reload"))
                .on_hover_text("The file as the map is now, over what's typed");
            mark("uiJsonReload", &r);
            reload |= r.clicked();
            // (the file's own object is never folded by Fold all, so one arrow isn't enough)
            let dropped = if self.json.broken {
                " (the box is made again from the whole file: what was typed since the folded line changed is dropped)"
            } else {
                ""
            };
            let f = ui
                .add_enabled(self.json.arrows.len() > 1, egui::Button::new("Fold all"))
                .on_hover_text(format!(
                    "Every object and list that spans lines on one line{dropped}"
                ));
            mark("uiJsonFoldAll", &f);
            fold_all |= f.clicked();
            let u = ui
                .add_enabled(self.json.folded > 0, egui::Button::new("Unfold all"))
                .on_hover_text(format!("Every folded line opened again{dropped}"));
            mark("uiJsonUnfoldAll", &u);
            unfold_all |= u.clicked();
        });
        ui.label(
            RichText::new(&path)
                .monospace()
                .size(11.0)
                .color(egui::Color32::GRAY),
        );
        hint(ui, &format!("{} bytes, as Save writes it. Edit and Apply (Ctrl+Enter); Undo takes an applied edit back. The arrows fold a list or an object to one line.", made.len()));
        if self.json.stale {
            warn(
                ui,
                "The map changed; Reload to see it (what's typed is kept until then)",
            );
        }
        if let Some(e) = &self.json.error {
            ui.label(
                RichText::new(e)
                    .size(11.0)
                    .color(egui::Color32::from_rgb(255, 110, 110)),
            );
            if self.json.broken {
                hint(ui, "Put the line back as it was, or Unfold all (or Reload): the box is then made again from the whole file, and what was typed since the line changed is dropped.");
            }
        }
        crate::platform::set_hook("json", &format!("{path};{}", made.len()));
        crate::platform::set_hook("jsonError", self.json.error.as_deref().unwrap_or(""));
        crate::platform::set_hook(
            "jsonFolds",
            &format!(
                "{};{};{}",
                self.json.folded,
                self.json.view.lines().count(),
                self.json.text.lines().count()
            ),
        );
        let id = egui::Id::new("json-text");
        // (taken before the box sees it, or Enter would go into the text too)
        apply |= ui.memory(|m| m.has_focus(id))
            && ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::Enter));
        egui::ScrollArea::both()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                // the gutter at the left, the box after it; the arrows are put on the box's
                // rows once it's laid out (it doesn't wrap: a row is a line)
                let (left, out) = ui
                    .horizontal_top(|ui| {
                        let left = ui.cursor().min.x;
                        ui.add_space(GUTTER);
                        let out = egui::TextEdit::multiline(&mut self.json.view)
                            .id(id)
                            .code_editor()
                            .desired_width(f32::INFINITY)
                            .show(ui);
                        (left, out)
                    })
                    .inner;
                mark("uiJsonText", &out.response);
                if out.response.changed() {
                    self.json_typed();
                }
                toggled = self.json_gutter(ui, left, &out);
            });
        if let Some(p) = picked {
            self.json_pick(p);
        } else if reload {
            self.json_reload();
        } else if apply && self.json_edited() {
            self.json_apply();
        } else if fold_all {
            self.json_fold_all();
        } else if unfold_all {
            self.json_unfold_all();
        } else if let Some(p) = toggled {
            self.json_toggle(&p);
        }
    }

    /// The gutter's arrows, one on each row of the box that opens a span (pointing down
    /// open, right folded), from the box's rows as laid out; the path of the one clicked.
    /// Only the rows in view get one; the first few get a mark for the checks
    /// (`uiJsonFold_<path>`, `[`, `]` and `.` as `_`; the file's own is `uiJsonFold_file`).
    fn json_gutter(
        &self,
        ui: &mut egui::Ui,
        left: f32,
        out: &egui::text_edit::TextEditOutput,
    ) -> Option<String> {
        let mut toggled = None;
        // (a box that can't be read back has lines the arrows don't know of: none drawn)
        if self.json.broken {
            return None;
        }
        let clip = ui.clip_rect();
        let mut marked = 0;
        for a in &self.json.arrows {
            let Some(row) = out.galley.rows.get(a.line) else {
                break;
            };
            let row = row.rect().translate(out.galley_pos.to_vec2());
            let rect = egui::Rect::from_min_size(
                egui::pos2(left, row.min.y),
                egui::vec2(GUTTER, row.height()),
            );
            if !clip.intersects(rect) {
                continue;
            }
            let r = ui
                .interact(
                    rect,
                    ui.id().with(("json-fold", &a.path)),
                    egui::Sense::click(),
                )
                .on_hover_text(if a.folded {
                    format!("Unfold {}", name_of(&a.path))
                } else {
                    format!("Fold {}", name_of(&a.path))
                });
            if marked < MARKED_ARROWS {
                marked += 1;
                let path = if a.path.is_empty() {
                    "file".to_string()
                } else {
                    a.path.replace(['[', ']', '.'], "_")
                };
                mark(&format!("uiJsonFold_{path}"), &r);
            }
            let icon = rect.shrink2(egui::vec2(3.0, (row.height() - 8.0).max(0.0) / 2.0));
            egui::collapsing_header::paint_default_icon(
                ui,
                if a.folded { 0.0 } else { 1.0 },
                &r.clone().with_new_rect(icon),
            );
            if r.clicked() {
                toggled = Some(a.path.clone());
            }
        }
        toggled
    }
}

/// How a span's path reads in a hint: `terrain[3]`, or the whole file.
fn name_of(path: &str) -> &str {
    if path.is_empty() {
        "the whole file"
    } else {
        path
    }
}

/// What the text of a file read back is.
enum Read {
    /// the map, rebuilt from its files with the one edited in
    Map(Box<world::WorldMap>),
    World(World),
}

/// A square's rows as the map cuts them: as many as its square has within the map, each as
/// long (the cells of a row too short or too long would land on the wrong cells or be lost
/// without a word: the check only says rows past the square's size).
fn square_shape(m: &Map, c: &Chunk) -> Vec<String> {
    let n = m.chunk as i32;
    let w = (m.width as i32 - c.chunk[0] * n).clamp(0, n) as usize;
    let h = (m.height as i32 - c.chunk[1] * n).clamp(0, n) as usize;
    let name = format!("maps/{}: chunk {}_{}.json", m.id, c.chunk[0], c.chunk[1]);
    let mut out = vec![];
    let mut rows = |what: &str, lens: Vec<usize>, optional: bool| {
        if optional && lens.is_empty() {
            return;
        }
        if lens.len() != h {
            out.push(format!(
                "{name}: {} {what} rows, the square is {h} high",
                lens.len()
            ));
        }
        for (i, l) in lens.into_iter().enumerate().filter(|&(_, l)| l != w) {
            out.push(format!(
                "{name}: {what} row {i} has {l} cells, the square is {w} wide"
            ));
        }
    };
    rows("terrain", c.terrain.iter().map(Vec::len).collect(), false);
    rows("levels", c.levels.iter().map(Vec::len).collect(), false);
    rows("areas", c.areas.iter().map(Vec::len).collect(), true);
    rows("zones", c.zones.iter().map(Vec::len).collect(), true);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use content::{Piece, World, CHUNK};
    use std::sync::Arc;

    fn scratch(name: &str) -> std::path::PathBuf {
        let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../build/tests")
            .join(format!("json-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        root
    }

    /// The panel's files for a chunked map in a world are its record, each square that isn't
    /// blank and the world, each word for word what Save writes to that path.
    #[test]
    fn the_panel_shows_the_files_as_save_writes_them() {
        let mut ed = super::super::jumps::tests::editor();
        // a chunked map two squares wide, the second square blank
        let mut map = world::WorldMap::new("field", "Field", CHUNK as usize + 4, 6, "grass");
        map.chunk = CHUNK;
        map.level[3 * map.width + 2] = 3;
        ed.map = map;
        let world = World {
            id: "isle".into(),
            name: "Isle".into(),
            pieces: vec![Piece {
                map: "field".into(),
                at: [0, 0],
            }],
        };
        let mut c = (*ed.content).clone();
        c.worlds.put(world.clone(), Space::Content);
        ed.content = Arc::new(c);
        let (record, chunks) = ed.map.records();
        assert!(
            record.chunked() && chunks.len() == 1 && chunks[0].chunk == [0, 0],
            "the blank square has no record: {:?}",
            chunks.iter().map(|c| c.chunk).collect::<Vec<_>>()
        );

        let files = ed.json_files();
        assert_eq!(
            files.iter().map(|f| f.pick.clone()).collect::<Vec<_>>(),
            [Pick::Map, Pick::Chunk(0, 0), Pick::World],
            "the blank square left out"
        );
        assert_eq!(
            files.iter().map(|f| f.path.as_str()).collect::<Vec<_>>(),
            [
                "content/data/maps/field.json",
                "content/data/maps/field/0_0.json",
                "content/data/worlds/isle.json"
            ]
        );
        assert_eq!(
            files.iter().map(File::label).collect::<Vec<_>>(),
            ["Map record", "Chunk 0,0", "World"]
        );

        let root = scratch("chunked");
        content::disk::save(&root, Space::Content, &record).unwrap();
        content::disk::save_chunks(&root, Space::Content, &record, &chunks).unwrap();
        content::disk::save(&root, Space::Content, &world).unwrap();
        for f in &files {
            let written = std::fs::read_to_string(root.join(&f.path)).unwrap();
            assert_eq!(f.text, written, "{}", f.path);
        }
        assert!(
            files[1].text.contains("\"chunk\": [0, 0]"),
            "{}",
            files[1].text
        );
        let _ = std::fs::remove_dir_all(&root);

        // the pick: the map's record first; a square picked; one that isn't there any more
        // falls back on the record
        assert_eq!(ed.json_file().pick, Pick::Map);
        ed.json.pick = Pick::Chunk(0, 0);
        assert_eq!(ed.json_file().path, "content/data/maps/field/0_0.json");
        ed.json.pick = Pick::Chunk(1, 0);
        assert_eq!(ed.json_file().pick, Pick::Map, "a blank square has no file");
        ed.json.pick = Pick::World;
        assert_eq!(ed.json_file().path, "content/data/worlds/isle.json");
    }

    /// The test editor's map cut in chunks (two squares wide, the second blank, the cell
    /// 2, 3 at level 3) in the world "isle", the square 0, 0 picked and shown.
    pub(super) fn chunked() -> MapEditor {
        let mut ed = super::super::jumps::tests::editor();
        let mut map = world::WorldMap::new("field", "Field", CHUNK as usize + 4, 6, "grass");
        map.chunk = CHUNK;
        map.level[3 * map.width + 2] = 3;
        ed.map = map;
        let mut c = (*ed.content).clone();
        c.worlds.put(
            World {
                id: "isle".into(),
                name: "Isle".into(),
                pieces: vec![Piece {
                    map: "field".into(),
                    at: [0, 0],
                }],
            },
            Space::Content,
        );
        ed.content = Arc::new(c);
        ed.json.pick = Pick::Chunk(0, 0);
        ed.json_reload();
        ed
    }

    /// The square shown, read back, changed by `f`, and typed into the box.
    fn type_square(ed: &mut MapEditor, f: impl FnOnce(&mut Chunk)) {
        let mut c: Chunk = serde_json::from_str(&ed.json.text).unwrap();
        f(&mut c);
        ed.json.text = content::to_text(&c);
        assert!(ed.json_edited());
    }

    /// One cell raised in a square's text: applied as one Undo step, the text then what Save
    /// writes; Undo takes it back.
    #[test]
    fn a_square_edited_is_applied_and_undone() {
        let mut ed = chunked();
        let w = ed.map.width;
        let (undo, before) = (ed.undo.len(), ed.map.records());
        ed.dirty = false;
        type_square(&mut ed, |c| c.levels[3][2] = 5);
        ed.json_apply();
        assert_eq!(ed.json.error, None);
        assert_eq!(ed.map.level[3 * w + 2], 5, "the cell raised");
        assert_eq!(ed.undo.len(), undo + 1, "one Undo step");
        assert!(ed.dirty);
        assert_eq!(ed.status, "Applied content/data/maps/field/0_0.json");
        assert!(!ed.json_edited(), "the box shows the file as it is now");
        assert_eq!(
            ed.json.text,
            content::to_text(&ed.map.records().1[0]),
            "as Save writes it"
        );
        ed.undo();
        assert_eq!(ed.map.level[3 * w + 2], 3);
        assert_eq!(ed.map.records(), before, "the map as it was");
    }

    /// The map's record edited: its name changes, one Undo step; the same text again has
    /// nothing to apply.
    #[test]
    fn the_record_edited_is_applied() {
        let mut ed = super::super::jumps::tests::editor();
        ed.json_reload();
        let undo = ed.undo.len();
        ed.json.text = ed
            .json
            .text
            .replace("\"name\": \"Field\"", "\"name\": \"Big field\"");
        ed.json_apply();
        assert_eq!(ed.json.error, None);
        assert_eq!(ed.map.name, "Big field");
        assert_eq!(ed.undo.len(), undo + 1);
        assert_eq!(ed.map.buildings.len(), 1, "the rest of the map kept");
        // whitespace alone changes nothing
        ed.json.text = ed.json.text.replace("{\n", "{\n\n");
        ed.json_apply();
        assert_eq!(ed.undo.len(), undo + 1);
        assert!(ed.status.starts_with("Nothing to apply"), "{}", ed.status);
    }

    /// Text that can't be read, or a square with a row too short: refused with the reason,
    /// the map and the typing as they were.
    #[test]
    fn bad_text_leaves_the_map_as_it_was() {
        let mut ed = chunked();
        let (undo, before) = (ed.undo.len(), ed.map.records());
        ed.json.text = "{ \"map\": \"field\", ".into();
        ed.json_apply();
        let e = ed.json.error.clone().expect("an error");
        assert!(e.contains("line 1 column"), "{e}");
        assert_eq!(ed.json.text, "{ \"map\": \"field\", ", "the typing kept");

        ed.json_reload();
        type_square(&mut ed, |c| {
            c.levels[3].pop();
        });
        ed.json_apply();
        let e = ed.json.error.clone().expect("an error");
        assert!(
            e.contains(
                "maps/field: chunk 0_0.json: levels row 3 has 63 cells, the square is 64 wide"
            ),
            "{e}"
        );
        // a level past the world's, said by the content check
        ed.json_reload();
        type_square(&mut ed, |c| c.levels[0][0] = 100);
        ed.json_apply();
        let e = ed.json.error.clone().expect("an error");
        assert!(
            e.contains("maps/field: chunk 0_0.json: levels must be"),
            "{e}"
        );
        assert_eq!(
            (ed.undo.len(), ed.map.records()),
            (undo, before),
            "nothing changed"
        );

        // a map of rows: a row too short, said by the content check
        let mut ed = super::super::jumps::tests::editor();
        ed.json_reload();
        let mut m: Map = serde_json::from_str(&ed.json.text).unwrap();
        m.levels[2].pop();
        ed.json.text = content::to_text(&m);
        let before = ed.map.records();
        ed.json_apply();
        let e = ed.json.error.clone().expect("an error");
        assert!(
            e.contains("maps/field: levels row 2 has 11 cells, the map is 12 wide"),
            "{e}"
        );
        assert_eq!(ed.map.records(), before);
    }

    /// A new id in the record, the square's or the world's: refused.
    #[test]
    fn an_id_change_is_refused() {
        let mut ed = chunked();
        let (undo, before) = (ed.undo.len(), ed.map.records());
        type_square(&mut ed, |c| c.chunk = [1, 0]);
        ed.json_apply();
        assert!(
            ed.json
                .error
                .as_deref()
                .is_some_and(|e| e.contains("A square's map and place are its file's name")),
            "{:?}",
            ed.json.error
        );

        ed.json.pick = Pick::Map;
        ed.json_reload();
        ed.json.text = ed
            .json
            .text
            .replace("\"id\": \"field\"", "\"id\": \"meadow\"");
        ed.json_apply();
        assert!(
            ed.json
                .error
                .as_deref()
                .is_some_and(|e| e.contains("the id is \"meadow\"")),
            "{:?}",
            ed.json.error
        );
        assert_eq!(
            (ed.undo.len(), ed.map.records(), ed.map.id.as_str()),
            (undo, before, "field")
        );

        ed.json.pick = Pick::World;
        ed.json_reload();
        ed.json.text = ed
            .json
            .text
            .replace("\"id\": \"isle\"", "\"id\": \"atoll\"");
        ed.json_apply();
        assert!(
            ed.json
                .error
                .as_deref()
                .is_some_and(|e| e.contains("the id is \"atoll\"")),
            "{:?}",
            ed.json.error
        );
        assert!(!ed.worlds.dirty);
    }

    /// The world edited: its draft, to be saved; not a step of the map's Undo.
    #[test]
    fn the_world_edited_becomes_its_draft() {
        let mut ed = chunked();
        ed.json.pick = Pick::World;
        ed.json_reload();
        let undo = ed.undo.len();
        ed.json.text = ed
            .json
            .text
            .replace("\"name\": \"Isle\"", "\"name\": \"Green isle\"");
        ed.json_apply();
        assert_eq!(ed.json.error, None);
        assert!(ed.worlds.dirty);
        assert_eq!(ed.world_record().map(|w| w.name), Some("Green isle".into()));
        assert_eq!(ed.undo.len(), undo);
        assert!(!ed.json_edited());
    }

    /// The map changing under text typed and not applied: the typing kept, the panel saying
    /// so; Reload shows the map as it is.
    #[test]
    fn typing_survives_a_change_to_the_map() {
        let mut ed = chunked();
        let ctx = egui::Context::default();
        let frame = |ed: &mut MapEditor, t: f64| {
            let input = egui::RawInput {
                time: Some(t),
                ..Default::default()
            };
            ctx.run_ui(input, |ui| ed.json_panel(ui))
                .textures_delta
                .clear();
        };
        frame(&mut ed, 0.0);
        type_square(&mut ed, |c| c.levels[0][0] = 2);
        let typed = ed.json.text.clone();
        frame(&mut ed, 0.1);
        assert!(!ed.json.stale);
        // a brush stroke somewhere else
        ed.checkpoint();
        ed.map.level[1] = 4;
        frame(&mut ed, 0.2);
        assert!(ed.json.stale, "the panel says the map changed");
        assert_eq!(ed.json.text, typed, "the typing kept");
        ed.json_reload();
        assert!(!ed.json.stale && !ed.json_edited());
        let shown: Chunk = serde_json::from_str(&ed.json.text).unwrap();
        assert_eq!(
            (shown.levels[0][0], shown.levels[0][1]),
            (0, 4),
            "the change shown, the typing gone"
        );
    }

    /// A row folded: the box shows one line for it and the whole text stays whole; the
    /// gutter's arrow for it points at a folded line; the hook counts it.
    #[test]
    fn a_fold_shrinks_the_box_and_keeps_the_text() {
        let mut ed = chunked();
        let whole = ed.json.text.clone();
        assert_eq!(ed.json.view, whole, "nothing folded at first");
        assert_eq!(ed.json.arrows.len(), 1 + 2 + 12);
        ed.json_toggle("terrain[0]");
        assert_eq!(ed.json.text, whole, "the whole text kept");
        assert_eq!(
            ed.json.view.lines().count(),
            whole.lines().count() - CHUNK as usize - 1
        );
        assert!(
            ed.json.view.contains("\n    [ … 64 items ],\n"),
            "{}",
            ed.json.view
        );
        assert_eq!(ed.json.folded, 1);
        let a = ed
            .json
            .arrows
            .iter()
            .find(|a| a.path == "terrain[0]")
            .unwrap();
        assert!(a.folded);
        assert_eq!(
            ed.json.view.lines().nth(a.line),
            Some("    [ … 64 items ],")
        );
        assert!(!ed.json_edited(), "a fold isn't an edit");
        // a frame: the hook says so, and Apply has nothing
        let ctx = egui::Context::default();
        ctx.run_ui(egui::RawInput::default(), |ui| ed.json_panel(ui))
            .textures_delta
            .clear();
        assert_eq!(
            crate::platform::hook("jsonFolds").as_deref(),
            Some(format!("1;{};{}", whole.lines().count() - 65, whole.lines().count()).as_str())
        );
        assert!(
            ed.json.folds.contains("terrain[0]"),
            "the fold survives a frame"
        );
        ed.json_toggle("terrain[0]");
        assert_eq!((ed.json.view.as_str(), ed.json.folded), (whole.as_str(), 0));
        // Fold all: every list on one line but the file itself; Unfold all: the text again
        ed.json_fold_all();
        assert_eq!(
            ed.json.folded, 2,
            "terrain and levels, their rows inside them"
        );
        assert_eq!(ed.json.view, "{\n  \"map\": \"field\",\n  \"chunk\": [0, 0],\n  \"terrain\": [ … 6 items ],\n  \"levels\": [ … 6 items ]\n}\n");
        ed.json_unfold_all();
        assert_eq!(ed.json.view, whole);
    }

    /// Typing beside a folded span and applying: the cell raised, the fold still there, the
    /// box showing the applied file folded the same way; Reload keeps the folds too.
    #[test]
    fn an_edit_beside_a_fold_is_applied_and_the_fold_stays() {
        let mut ed = chunked();
        let w = ed.map.width;
        ed.json_toggle("terrain");
        let undo = ed.undo.len();
        // levels row 3, cell 2 is 3: raised to 5 in the box
        let at = ed.json.view.find("      3,\n").expect("the raised cell");
        ed.json.view.replace_range(at..at + 9, "      5,\n");
        ed.json_typed();
        assert_eq!(ed.json.error, None);
        assert!(!ed.json.broken);
        assert!(ed.json_edited());
        let typed: Chunk = serde_json::from_str(&ed.json.text).unwrap();
        assert_eq!(typed.levels[3][2], 5, "the whole text has the typing");
        ed.json_apply();
        assert_eq!(ed.json.error, None);
        assert_eq!(ed.map.level[3 * w + 2], 5, "the cell raised");
        assert_eq!(ed.undo.len(), undo + 1);
        assert!(ed.json.folds.contains("terrain"), "the fold stays");
        assert!(
            ed.json.view.contains("\"terrain\": [ … 6 items ],"),
            "{}",
            ed.json.view
        );
        assert_eq!(ed.json.text, content::to_text(&ed.map.records().1[0]));
        ed.json_reload();
        assert!(ed.json.folds.contains("terrain") && ed.json.folded == 1);
    }

    /// Another file picked: the folds go with the one left; the file's own are its own.
    #[test]
    fn picking_another_file_drops_the_folds() {
        let mut ed = chunked();
        ed.json_fold_all();
        assert_eq!(ed.json.folded, 2);
        ed.json_pick(Pick::Map);
        assert!(ed.json.folds.is_empty() && ed.json.shown.is_none());
        let ctx = egui::Context::default();
        ctx.run_ui(egui::RawInput::default(), |ui| ed.json_panel(ui))
            .textures_delta
            .clear();
        assert_eq!(ed.json.pick, Pick::Map);
        assert_eq!(
            (ed.json.folded, ed.json.view.as_str()),
            (0, ed.json.text.as_str())
        );
        assert!(
            !ed.json.arrows.is_empty()
                && ed
                    .json
                    .arrows
                    .iter()
                    .all(|a| !a.path.starts_with("terrain[")),
            "the record's own spans (a chunked record keeps no rows): {:?}",
            ed.json.arrows
        );
    }

    /// An opener typed above a folded span (`"chunk": [0, 0],` passing through
    /// `"chunk": [`): the rows stay whole behind the box, the fold follows the span, and
    /// the line finished puts everything back as it was.
    #[test]
    fn typing_an_opener_above_a_fold_keeps_its_rows() {
        let mut ed = chunked();
        let whole = ed.json.text.clone();
        ed.json_toggle("terrain");
        let shown = ed.json.view.clone();
        ed.json.view = shown.replacen("\"chunk\": [0, 0],", "\"chunk\": [", 1);
        ed.json_typed();
        assert!(!ed.json.broken && ed.json.error.is_none());
        assert_eq!(
            ed.json.text.lines().count(),
            whole.lines().count(),
            "the rows kept"
        );
        assert!(
            ed.json.folds.contains("chunk.terrain"),
            "{:?}",
            ed.json.folds
        );
        assert_eq!(ed.json.folded, 1);
        assert!(
            ed.json.view.contains("\"terrain\": [ … 6 items ],"),
            "{}",
            ed.json.view
        );
        ed.json.view = ed
            .json
            .view
            .replacen("\"chunk\": [", "\"chunk\": [0, 0],", 1);
        ed.json_typed();
        assert_eq!(ed.json.text, whole);
        assert_eq!(ed.json.folds, ["terrain".to_string()].into_iter().collect());
        assert_eq!(ed.json.view, shown);
        assert!(!ed.json_edited());
    }

    /// A folded line changed in the box: refused, the whole text as it was, Apply waiting;
    /// the fold toggled puts the box right again.
    #[test]
    fn a_changed_folded_line_is_refused() {
        let mut ed = chunked();
        ed.json_toggle("levels");
        let (whole, undo, before) = (ed.json.text.clone(), ed.undo.len(), ed.map.records());
        let line = "  \"levels\": [ … 6 items ]";
        let at = ed.json.view.find(line).unwrap();
        ed.json
            .view
            .replace_range(at..at + line.len(), "  \"levels\": [ … 7 items ]");
        ed.json_typed();
        assert!(ed.json.broken);
        let e = ed.json.error.clone().expect("refused");
        assert_eq!(
            e,
            "levels is folded and its line was changed or taken out; unfold it to edit it"
        );
        assert_eq!(ed.json.text, whole, "the whole text as it was");
        assert!(!ed.json_edited());
        ed.json_apply();
        assert_eq!(
            (ed.undo.len(), ed.map.records()),
            (undo, before),
            "nothing applied"
        );
        assert!(ed.json.broken, "still waiting");
        // the frame shows the reason
        let ctx = egui::Context::default();
        ctx.run_ui(egui::RawInput::default(), |ui| ed.json_panel(ui))
            .textures_delta
            .clear();
        assert_eq!(
            crate::platform::hook("jsonError").as_deref(),
            Some(e.as_str())
        );
        // the line put back: read again
        let at = ed.json.view.find("… 7 items").unwrap();
        ed.json
            .view
            .replace_range(at..at + "… 7 items".len(), "… 6 items");
        ed.json_typed();
        assert!(!ed.json.broken && ed.json.error.is_none());
        // changed again, then the span unfolded: the box whole again
        ed.json.view.push_str("{ … 1 field }\n");
        let at = ed.json.view.find(line).unwrap();
        ed.json
            .view
            .replace_range(at..at + line.len(), "  \"levels\": [ … 6 items ],");
        ed.json_typed();
        assert!(ed.json.broken);
        ed.json_toggle("levels");
        assert!(!ed.json.broken && ed.json.error.is_none());
        assert_eq!(ed.json.view, whole);
    }

    /// A map of rows in no world: one file, its record.
    #[test]
    fn a_map_of_rows_has_one_file() {
        let ed = super::super::jumps::tests::editor();
        let files = ed.json_files();
        assert_eq!(files.len(), 1);
        assert_eq!(files[0].path, "content/data/maps/field.json");
        assert_eq!(files[0].text, content::to_text(&ed.map.records().0));
    }
}
