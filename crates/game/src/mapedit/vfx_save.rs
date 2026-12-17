//! Saving the Visual effects panel's records as every other tool's: a change made in the panel
//! goes into the content at once (`commit_vfx`: the record in its space, a new one in `content/`),
//! noted to be saved, so the editor's own review marks, auto-save and Publish see it. Save (the
//! panel's, Ctrl+S, or auto-save) writes each one noted into `<space>/data/vfx/<id>.json` or
//! `<space>/data/emitters/<id>.json` on the desktop, keeps it in the browser (or downloads it).
//! A new system is made here too (`new_vfx`), so nothing is typed as JSON.
//!
//! Hooks for the checks: `vfxdirty` (how many records wait to be saved).

use std::sync::Arc;

use content::{Space, VfxSystem};

use super::vfx_edit::Picked;
use super::vfx_view::Doc;
use super::{slug_ok, MapEditor};

/// The collection a record of the panel is in, and its id.
fn key(doc: &Doc) -> (&'static str, String) {
    match doc {
        Doc::System(s) => ("vfx", s.id.clone()),
        Doc::Emitter(e) => ("emitters", e.id.clone()),
    }
}

impl MapEditor {
    /// A record as it's been changed in the panel, put into the content (in its space; a new
    /// one in `content/`) and noted to be saved.
    pub(super) fn commit_vfx(&mut self, doc: Doc) {
        let mut c = (*self.content).clone();
        let k = key(&doc);
        match doc {
            Doc::System(s) => {
                if c.vfx.get(&s.id) == Some(&s) {
                    return;
                }
                let space = c.vfx.entry(&s.id).map_or(Space::Content, |e| e.space);
                c.vfx.put(s, space);
            }
            Doc::Emitter(e) => {
                if c.emitters.get(&e.id) == Some(&e) {
                    return;
                }
                let space = c.emitters.entry(&e.id).map_or(Space::Content, |x| x.space);
                c.emitters.put(e, space);
            }
        }
        self.content = Arc::new(c);
        self.vfx_dirty.insert(k);
        self.vfx_content_changed();
    }

    /// A new particle system, `id`, in `content/`: named after its id, a two-second loop (a
    /// system plays as a loop unless its author unticks it; a file with no `loop` still plays
    /// once), no emitter yet (the panel's Add emitter adds them); opened in the panel. False when
    /// the id won't do (the status line says why).
    pub(super) fn new_vfx(&mut self, id: &str) -> bool {
        if !slug_ok(id) || self.content.vfx.contains(id) {
            self.status = "A visual effect's id: lowercase letters, digits, _ or -, and not taken".into();
            return false;
        }
        let s = VfxSystem { id: id.to_string(), name: super::assets::title(id), duration: 2.0, looping: true, ..Default::default() };
        let mut c = (*self.content).clone();
        c.vfx.put(s, Space::Content);
        self.content = Arc::new(c);
        self.vfx_dirty.insert(("vfx", id.to_string()));
        self.vfx_content_changed();
        self.open_vfx(Picked::System(id.to_string()));
        self.status = format!("{id}: a new visual effect, for content/");
        true
    }

    /// The panel's Save: what's changed there written, nothing else; the status line says what.
    pub(super) fn save_vfx_now(&mut self) {
        if self.review.is_some() {
            self.status = "Reviewing a pull request: nothing is saved".into();
            return;
        }
        self.save_vfx();
        self.note_saved(&["vfx", "emitters"]);
    }

    /// Writes the visual effects changed here: into their space on the desktop, kept in the
    /// browser (or downloaded).
    pub(super) fn save_vfx(&mut self) {
        let keys: Vec<(&'static str, String)> = self.vfx_dirty.iter().cloned().collect();
        let mut done = 0;
        let mut errors = vec![];
        #[cfg(not(target_arch = "wasm32"))]
        {
            let root = std::path::PathBuf::from(std::env::var("GAME_ROOT").unwrap_or_else(|_| ".".into()));
            for (collection, id) in &keys {
                let written = match *collection {
                    "vfx" => self.content.vfx.entry(id).map(|e| content::disk::save(&root, e.space, &e.value)),
                    _ => self.content.emitters.entry(id).map(|e| content::disk::save(&root, e.space, &e.value)),
                };
                match written {
                    Some(Ok(_)) => done += 1,
                    Some(Err(e)) => errors.push(e),
                    None => {}
                }
            }
            self.status = format!("Saved {done} visual effect{}", if done == 1 { "" } else { "s" });
        }
        #[cfg(target_arch = "wasm32")]
        {
            for (collection, id) in &keys {
                let name = format!("{id}.json");
                let written = match *collection {
                    "vfx" => self.content.vfx.entry(id).map(|e| super::saving::browser_save_record(e.space, &e.value, &name)),
                    _ => self.content.emitters.entry(id).map(|e| super::saving::browser_save_record(e.space, &e.value, &name)),
                };
                match written {
                    Some(Ok(_)) => done += 1,
                    Some(Err(e)) => errors.push(e),
                    None => {}
                }
            }
            let what = format!("{done} visual effect{}", if done == 1 { "" } else { "s" });
            self.status = if super::saving::keeps() { format!("Saved {what} in this browser") } else { format!("Downloaded {what} (into <space>/data/vfx/ or emitters/)") };
        }
        if errors.is_empty() {
            self.vfx_dirty.clear();
        } else {
            self.status = format!("{} · not saved: {}", self.status, errors.join("; "));
        }
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;
    use crate::mapedit::vfx_graph::{Intent, Item};
    use crate::mapedit::vfx_view::{self, Edit, Place};

    /// The tests that write share one root for the process (as the asset tests: GAME_ROOT is one
    /// for the process), each with ids of its own.
    fn test_root() -> std::path::PathBuf {
        let root = std::env::temp_dir().join(format!("bf-editor-tests-{}", std::process::id()));
        std::fs::create_dir_all(root.join("content/data/props")).unwrap();
        std::env::set_var("GAME_ROOT", &root);
        root
    }

    fn frame(ctx: &egui::Context, ed: &mut MapEditor) {
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1200.0, 800.0));
        crate::platform::clear_hooks();
        let mut out = ctx.run_ui(egui::RawInput { screen_rect: Some(screen), ..Default::default() }, |ui| ed.vfx_panel(ui));
        out.textures_delta.clear();
    }

    /// A system made in the panel with no JSON typed (New, an emitter added, a module in its
    /// lane, the emitter moved, a comment), saved; read back from the disk it is the same record,
    /// and the panel draws the same graph, laid out where it was left.
    #[test]
    fn a_system_made_and_saved_reloads_as_it_was_drawn() {
        let root = test_root();
        let ctx = egui::Context::default();
        crate::title::install_fonts(&ctx);
        let mut ed = MapEditor::new(Arc::new(content::Content::default()), None, crate::platform::Files::new("."));
        assert!(!ed.new_vfx("Bad id"));
        assert!(ed.new_vfx("saved_sparks"));
        assert!(!ed.new_vfx("saved_sparks"), "taken");
        assert!(ed.unsaved());
        let new = ed.content.vfx.get("saved_sparks").unwrap();
        assert_eq!((new.duration, new.looping, new.is_area()), (2.0, true, false), "a two-second loop, at a point");
        frame(&ctx, &mut ed);
        assert_eq!(crate::platform::hook("vfxedit").as_deref(), Some("saved_sparks"));
        // what the panel's buttons and canvas ask, as they'd ask it
        let edit = |ed: &mut MapEditor, e: Edit| {
            ed.vfx_edit.test_edit(&ed.content.clone(), e);
            frame(&ctx, ed);
        };
        edit(&mut ed, Edit::AddEmitter);
        let emitter = ed.content.vfx.get("saved_sparks").unwrap().emitters[0].id.clone();
        edit(&mut ed, Edit::Canvas(Intent::Move { items: vec![Item::Node(emitter.clone())], by: [5, -3] }));
        edit(&mut ed, Edit::Canvas(Intent::AddNote(crate::mapedit::vfx_graph::Note { id: "comment1".into(), text: "sparks fly".into(), at: [2, 2], size: [0, 0], colour: [0; 3] })));
        ed.vfx_edit.test_place(Place::Emitter(emitter.clone()));
        edit(&mut ed, Edit::AddModule(content::VfxLane::Update, "spawn_rate".into()));
        let made = ed.content.vfx.get("saved_sparks").unwrap().clone();
        assert_eq!(made.layout.get(&emitter).copied().map(|at| at != [0, 0]), Some(true), "moved: {:?}", made.layout);
        assert_eq!(made.notes.len(), 1);
        assert_eq!(made.emitters[0].update.as_ref().map(Vec::len), Some(1));
        assert_eq!(crate::platform::hook("vfxdirty").as_deref(), Some("1"));
        // the own-edits review sees it before it's saved
        assert!(ed.content.vfx.get("saved_sparks").is_some() && ed.saved.vfx.get("saved_sparks").is_none());

        ed.save_vfx_now();
        assert!(ed.status.starts_with("Saved 1 visual effect"), "{}", ed.status);
        assert!(ed.vfx_dirty.is_empty() && !ed.unsaved());
        assert_eq!(ed.saved.vfx.get("saved_sparks"), Some(&made), "noted as saved");
        let file = root.join("content/data/vfx/saved_sparks.json");
        let text = std::fs::read_to_string(&file).unwrap();
        assert_eq!(text, content::to_text(&made));
        assert!(text.contains("\"loop\": true") && !text.contains("placement") && !text.contains("\"area\""), "{text}");

        // reloaded from the disk: the same record, the same graph in both views
        let back = content::disk::load(&root);
        let again = back.vfx.get("saved_sparks").unwrap();
        assert_eq!(again, &made);
        for place in [Place::System, Place::Emitter(emitter)] {
            assert_eq!(vfx_view::view(&Doc::System(again.clone()), &place, &back), vfx_view::view(&Doc::System(made.clone()), &place, &ed.content));
        }
        std::fs::remove_file(file).ok();
    }

    /// A shared emitter changed in the panel is saved where it lives (its space, emitters/).
    #[test]
    fn a_shared_emitter_is_saved_in_its_space() {
        let root = test_root();
        let mut c = content::Content::default();
        c.emitters.put(serde_json::from_value(serde_json::json!({ "id": "saved_embers", "max_particles": 8 })).unwrap(), Space::Temporary);
        let mut ed = MapEditor::new(Arc::new(c), None, crate::platform::Files::new("."));
        ed.open_vfx(Picked::Emitter("saved_embers".into()));
        let mut e = ed.content.emitters.get("saved_embers").unwrap().clone();
        e.max_particles = Some(16);
        ed.commit_vfx(Doc::Emitter(e.clone()));
        ed.commit_vfx(Doc::Emitter(e.clone()));
        assert_eq!(ed.vfx_dirty.len(), 1);
        assert_eq!(ed.content.emitters.entry("saved_embers").unwrap().space, Space::Temporary, "kept in its space");
        ed.save_vfx_now();
        let file = root.join("temporary/data/emitters/saved_embers.json");
        assert_eq!(std::fs::read_to_string(&file).unwrap(), content::to_text(&e));
        std::fs::remove_file(file).ok();
    }
}
