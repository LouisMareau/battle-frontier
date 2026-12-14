//! The JSON panel: the files the map being edited is saved as, word for word as Save writes
//! them (`content::to_text`), to read, copy and edit: the map's record (`maps/<id>.json`),
//! each chunk square of a chunked map (`maps/<id>/<x>_<z>.json`, the blank ones left out as
//! Save leaves them) and the world the map belongs to (`worlds/<id>.json`). One file at a
//! time in the box (a chunk square runs to tens of kilobytes), made again when the map
//! changes. Apply (Ctrl+Enter) reads the text back: a map's file becomes the map, one Undo
//! step, as any other edit; the world becomes the world's draft, to be saved. Text that
//! can't be read, that the content check finds a new problem in, or that changes an id is
//! refused and the map stays as it was.

use content::{Chunk, Map, Space, World};
use egui::RichText;

use super::{hint, mark, warn, MapEditor};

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

#[derive(Default)]
pub(super) struct Json {
    pub open: bool,
    pub pick: Pick,
    /// the file shown: its path (from the project's root) and its text as it was made
    shown: Option<(String, String)>,
    /// the box's text: `shown`'s until it's typed into
    text: String,
    /// why the last Apply was refused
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

    /// The picked file made again, as Save would write it now, over whatever was typed.
    pub(super) fn json_reload(&mut self) {
        let f = self.json_file();
        self.json.pick = f.pick;
        self.json.text = f.text.clone();
        self.json.shown = Some((f.path, f.text));
        self.json.error = None;
        self.json.stale = false;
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
            // (a refused Apply leaves the text typed into, so its reason stays)
            if !self.json_edited() {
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
                    edited,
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
        });
        ui.label(
            RichText::new(&path)
                .monospace()
                .size(11.0)
                .color(egui::Color32::GRAY),
        );
        hint(ui, &format!("{} bytes, as Save writes it. Edit and Apply (Ctrl+Enter); Undo takes an applied edit back.", made.len()));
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
        }
        crate::platform::set_hook("json", &format!("{path};{}", made.len()));
        crate::platform::set_hook("jsonError", self.json.error.as_deref().unwrap_or(""));
        let id = egui::Id::new("json-text");
        // (taken before the box sees it, or Enter would go into the text too)
        apply |= ui.memory(|m| m.has_focus(id))
            && ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::Enter));
        egui::ScrollArea::both()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let r = ui.add(
                    egui::TextEdit::multiline(&mut self.json.text)
                        .id(id)
                        .code_editor()
                        .desired_width(f32::INFINITY),
                );
                mark("uiJsonText", &r);
                if r.changed() {
                    self.json.error = None;
                }
            });
        if let Some(p) = picked {
            self.json.pick = p;
            self.json.shown = None;
        } else if reload {
            self.json_reload();
        } else if apply && self.json_edited() {
            self.json_apply();
        }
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
    fn chunked() -> MapEditor {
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
