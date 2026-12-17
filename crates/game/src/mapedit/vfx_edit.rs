//! The Visual effects panel: a particle system (`data/vfx/`) or a shared emitter
//! (`data/emitters/`) edited as a graph on the canvas (`vfx_graph`), or read as its JSON. The
//! graph is the record's (`vfx_view`): the system's view (its user parameters, its emitters,
//! the events between them and the systems they spawn) and each emitter's (its lanes, renderers
//! and handlers; what it inherits from a shared emitter dimmed until it's overridden). A
//! double-click on an emitter opens its view, on a nested system that system, on what an
//! emitter inherits the shared emitter; Back returns. Every change is one Undo step on the
//! record, kept here while the editor runs (saving them comes with Save). The JSON tab shows
//! the record as Save would write it, to read, or to edit and Apply (Ctrl+Enter) as one Undo
//! step. A system plays beside it (`vfx_preview`), as it's been changed here. The asset
//! browser's Visual effects (in its top line) lists every one, to open here.
//!
//! Hooks for the checks: `vfxedit` (the record shown), `vfxview` (`system`, `emitter:<id>`,
//! `json`), `vfxnodes`, `vfxlinks`, `vfxzoom`, `vfxundo` ("back,forward"), `vfxtext` (a hash of
//! the record's text), `vfxinherit` (the lists the emitter shown inherits), `vfxsaid` (why the
//! last change wasn't made), `vfxproblems` (how many things the check says of it),
//! `vfxproblemtext` (what they are, one a line) and `vfxjsonsaid` (why the JSON tab's last
//! Apply was refused).

use std::sync::Arc;

use content::{Content, Space, VfxLane};
use egui::RichText;

use super::vfx_graph::{canvas, snap, undo::UndoStack, Graph, Intent, Item, Note, Pin};
use super::vfx_fields;
use super::vfx_view::{self, Doc, Edit, Place, Stack};
use super::{badge, hint, mark, warn, MapEditor};
use crate::platform;

/// The record shown: a system or a shared emitter, by id.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Picked {
    System(String),
    Emitter(String),
}

impl Picked {
    pub fn id(&self) -> &str {
        match self {
            Picked::System(id) | Picked::Emitter(id) => id,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub(super) enum Tab {
    #[default]
    Graph,
    Json,
}

/// A record opened: as it is now, its Undo, the view of it shown.
struct Draft {
    picked: Picked,
    doc: Doc,
    undo: UndoStack<Doc>,
    place: Place,
}

/// Where to go next: back, what a node double-clicked stands for, or another record.
enum Go {
    Back,
    Open(String),
    Record(Picked),
}

#[derive(Default)]
pub(super) struct VfxEdits {
    pub open: bool,
    pub picked: Option<Picked>,
    pub tab: Tab,
    view: canvas::View,
    /// the records opened, as they've been changed here (kept while the editor runs)
    drafts: Vec<Draft>,
    /// the records and views opened before the one shown (Back goes to the last)
    trail: Vec<(Picked, Place)>,
    /// the record and view the canvas last showed (another one is framed anew)
    shown: Option<(Picked, Place)>,
    /// why the last change asked for wasn't made
    said: Option<String>,
    /// the system shown, played on the view
    pub preview: super::vfx_preview::Preview,
    /// the id typed for a new system
    new_id: String,
    /// a user parameter's name being typed: which, and as typed
    typing: Option<(String, String)>,
    /// the field whose drag or typing has been one Undo step so far
    live: Option<String>,
    /// the content check's words on the record shown, as it's been changed here
    problems: Vec<String>,
    /// the JSON tab's text as typed (the record it's of, what that record's text was then, the
    /// text), and why the last Apply was refused
    json_typed: Option<(Picked, String, String)>,
    json_said: Option<String>,
}

/// Whether an output's value goes into an input: the same type, or an int into a float.
pub(super) fn fits(out: &Pin, input: &Pin) -> Result<(), String> {
    if out.ty == input.ty || (out.ty == "int" && input.ty == "float") {
        Ok(())
    } else {
        Err(format!("a {} doesn't go into a {}", out.ty, input.ty))
    }
}

/// A short hash of a text (the record's, for the checks).
fn hash(text: &str) -> String {
    format!("{:016x}", text.bytes().fold(0xcbf29ce484222325u64, |h, b| (h ^ b as u64).wrapping_mul(0x100000001b3)))
}

impl MapEditor {
    /// Opens a record in the panel (and the panel).
    pub(super) fn open_vfx(&mut self, p: Picked) {
        self.vfx_edit.picked = Some(p);
        self.vfx_edit.trail.clear();
        self.vfx_edit.open = true;
    }

    /// The content with the record shown as it's been changed here (what the preview plays), or
    /// the content as it is when nothing has been.
    pub(super) fn vfx_played(&self) -> Arc<Content> {
        let ed = &self.vfx_edit;
        let Some(d) = ed.picked.as_ref().and_then(|p| ed.drafts.iter().find(|d| d.picked == *p)).filter(|d| d.undo.depths() != (0, 0)) else {
            return self.content.clone();
        };
        let mut c = (*self.content).clone();
        match &d.doc {
            Doc::System(s) => {
                let space = c.vfx.entry(&s.id).map_or(Space::Temporary, |e| e.space);
                c.vfx.put(s.clone(), space);
            }
            Doc::Emitter(e) => {
                let space = c.emitters.entry(&e.id).map_or(Space::Temporary, |x| x.space);
                c.emitters.put(e.clone(), space);
            }
        }
        Arc::new(c)
    }

    /// The Visual effects panel.
    pub(super) fn vfx_panel(&mut self, ui: &mut egui::Ui) {
        let content = self.content.clone();
        let dirty = self.vfx_dirty.len();
        platform::set_hook("vfxdirty", &dirty.to_string());
        let (mut created, mut saving) = (None::<String>, false);
        // what the pull request under review (or the edits since the last save) changed in it
        if let Some(p) = self.vfx_edit.picked.clone() {
            let collection = if matches!(p, Picked::System(_)) { "vfx" } else { "emitters" };
            if let Some((k, about)) = self.review_changes(collection, p.id(), "") {
                let r = ui.horizontal(|ui| {
                    super::review::change_badge(ui, k);
                    hint(ui, &about);
                });
                mark("uiVfxChanged", &r.response);
            }
        }
        self.vfx_panel_inner(ui, &content, dirty, &mut created, &mut saving);
        // what was changed here goes into the content (to be saved, seen by the review marks)
        if let Some(doc) = self.vfx_edit.edited() {
            self.commit_vfx(doc);
        }
        if let Some(id) = created {
            if self.new_vfx(&id) {
                self.vfx_edit.new_id.clear();
            }
        }
        if saving {
            self.save_vfx_now();
        }
    }

    fn vfx_panel_inner(&mut self, ui: &mut egui::Ui, content: &Arc<Content>, dirty: usize, created: &mut Option<String>, saving: &mut bool) {
        let content = content.clone();
        let ed = &mut self.vfx_edit;
        let at = ed.draft(&content);
        // another record or view: framed anew
        let now = at.map(|i| (ed.drafts[i].picked.clone(), ed.drafts[i].place.clone()));
        if now != ed.shown {
            ed.shown = now;
            ed.view.selected.clear();
            ed.view.fit_next = true;
        }
        let mut graph = at.map(|i| vfx_view::view(&ed.drafts[i].doc, &ed.drafts[i].place, &content));
        // the content check's words on the record as it's been changed here, on their nodes
        if let (Some(i), Some(g)) = (at, graph.as_mut()) {
            let (lines, on) = vfx_view::problems(&ed.drafts[i].doc, &ed.drafts[i].place, g, &content);
            (g.problems, ed.problems) = (on, lines);
        }
        let (mut asked, mut edits, mut go) = (vec![], vec![], None);
        let mut fields: Vec<vfx_fields::Asked> = vec![];

        ui.horizontal_wrapped(|ui| {
            for (tab, label, name) in [(Tab::Graph, "Graph", "uiVfxTabGraph"), (Tab::Json, "JSON", "uiVfxTabJson")] {
                let r = ui.selectable_label(ed.tab == tab, label);
                mark(name, &r);
                if r.clicked() {
                    ed.tab = tab;
                }
            }
            ui.separator();
            let shown = ed.picked.as_ref().map_or("Pick a visual effect".to_string(), |p| p.id().to_string());
            let r = egui::ComboBox::from_id_salt("vfx-pick").selected_text(shown).width(200.0).show_ui(ui, |ui| {
                for e in content.vfx.entries() {
                    let p = Picked::System(e.value.id.clone());
                    let tag = if e.space == Space::Temporary { " · temporary" } else { "" };
                    if ui.selectable_label(ed.picked.as_ref() == Some(&p), format!("{} (system){tag}", e.value.id)).clicked() {
                        go = Some(Go::Record(p));
                    }
                }
                for e in content.emitters.entries() {
                    let p = Picked::Emitter(e.value.id.clone());
                    let tag = if e.space == Space::Temporary { " · temporary" } else { "" };
                    if ui.selectable_label(ed.picked.as_ref() == Some(&p), format!("{} (shared emitter){tag}", e.value.id)).clicked() {
                        go = Some(Go::Record(p));
                    }
                }
            });
            mark("uiVfxPick", &r.response);
            // a new system, and Save (what's changed here; Ctrl+S and Auto-save save it too)
            let id = ui.add(egui::TextEdit::singleline(&mut ed.new_id).hint_text("new_system_id").desired_width(110.0));
            mark("uiVfxNewId", &id);
            let new = ui.add_enabled(!ed.new_id.trim().is_empty(), egui::Button::new("New")).on_hover_text("A new particle system with this id, in content/");
            mark("uiVfxNew", &new);
            if new.clicked() {
                *created = Some(ed.new_id.trim().to_string());
            }
            let save = ui.add_enabled(dirty > 0, egui::Button::new(format!("Save {dirty} changed"))).on_hover_text("Writes the visual effects changed here (Ctrl+S and Auto-save save them too)");
            mark("uiVfxSave", &save);
            *saving = save.clicked();
            let (Some(i), Some(graph)) = (at, &graph) else { return };
            let d = &ed.drafts[i];
            // where: back to the system's view or the record before; the emitter's view of a system
            let back = ui.add_enabled(ed.can_back(i), egui::Button::new("‹ Back")).on_hover_text("To the system's view, or the record opened before");
            mark("uiVfxBack", &back);
            if back.clicked() {
                go = Some(Go::Back);
            }
            if let (Doc::System(_), Place::Emitter(e)) = (&d.doc, &d.place) {
                ui.label(RichText::new(format!("{} › {e}", d.picked.id())).strong());
            }
            if ed.tab != Tab::Graph {
                return;
            }
            ui.separator();
            let fit = ui.button("Fit").on_hover_text("Everything in sight");
            mark("uiVfxFit", &fit);
            if fit.clicked() {
                ed.view.fit_next = true;
            }
            ui.label(RichText::new(format!("{:.0}%", ed.view.zoom * 100.0)).color(egui::Color32::GRAY));
            let comment = ui.button("Comment").on_hover_text("A note on the canvas (double-click it to type)");
            mark("uiVfxComment", &comment);
            if comment.clicked() {
                asked.push(Intent::AddNote(Note { id: graph.fresh_note_id("comment"), text: "Comment".into(), at: canvas_centre(&ed.view), size: [0, 0], colour: [0; 3] }));
            }
            let group = ui.add_enabled(!ed.view.selected.is_empty(), egui::Button::new("Group")).on_hover_text("A box round what's picked: dragged by its title, it takes what it holds");
            mark("uiVfxGroup", &group);
            if group.clicked() {
                asked.extend(graph.group_around(&ed.view.selected, graph.fresh_note_id("group"), "Group".into()).map(Intent::AddNote));
            }
            let (back, forward) = d.undo.depths();
            let undo = ui.add_enabled(back > 0, egui::Button::new("Undo")).on_hover_text("Ctrl+Z with the canvas focused");
            mark("uiVfxUndo", &undo);
            if undo.clicked() {
                asked.push(Intent::Undo);
            }
            let redo = ui.add_enabled(forward > 0, egui::Button::new("Redo")).on_hover_text("Ctrl+Shift+Z or Ctrl+Y with the canvas focused");
            mark("uiVfxRedo", &redo);
            if redo.clicked() {
                asked.push(Intent::Redo);
            }
            ui.separator();
            if d.place == Place::System {
                let r = ui.button("Add emitter").on_hover_text("A new emitter in the system (double-click it to fill its lanes)");
                mark("uiVfxAddEmitter", &r);
                if r.clicked() {
                    edits.push(Edit::AddEmitter);
                }
                return;
            }
            let r = ui.menu_button("Add", |ui| {
                for lane in VfxLane::EMITTER {
                    let r = ui.menu_button(Stack::Lane(lane).label(), |ui| {
                        for def in content::VFX_CATALOGUE.iter().filter(|d| d.lanes.contains(&lane)) {
                            let r = ui.button(def.name);
                            mark(&format!("uiVfxAdd_{}_{}", lane.name(), def.name), &r);
                            if r.clicked() {
                                edits.push(Edit::AddModule(lane, def.name.into()));
                                ui.close();
                            }
                        }
                    });
                    mark(&format!("uiVfxAdd_{}", lane.name()), &r.response);
                }
                let r = ui.menu_button("Renderer", |ui| {
                    for ty in content::VFX_RENDERERS {
                        let r = ui.button(ty);
                        mark(&format!("uiVfxAdd_renderer_{ty}"), &r);
                        if r.clicked() {
                            edits.push(Edit::AddRenderer(ty.into()));
                            ui.close();
                        }
                    }
                });
                mark("uiVfxAdd_renderer", &r.response);
                let r = ui.button("Event handler");
                mark("uiVfxAdd_handler", &r);
                if r.clicked() {
                    edits.push(Edit::AddHandler);
                    ui.close();
                }
            });
            mark("uiVfxAdd", &r.response);
            // an emitter that extends a shared one: each list inherited or written over it
            let Some(shared) = vfx_view::shared_of(&d.doc, &d.place) else { return };
            let inherited = vfx_view::inherited_lists(&d.doc, &d.place);
            let r = ui.menu_button("Inherited", |ui| {
                hint(ui, &format!("What it takes from {shared}: a list it doesn't write is the shared one's, read only."));
                egui::Grid::new("vfx-inherited").num_columns(3).show(ui, |ui| {
                    for stack in Stack::ALL {
                        ui.label(stack.label());
                        if inherited.contains(&stack) {
                            let r = ui.button("Override").on_hover_text("Written here: the shared list copied, to change");
                            mark(&format!("uiVfxOverride_{}", stack.key()), &r);
                            if r.clicked() {
                                edits.push(Edit::Override(stack));
                            }
                        } else {
                            let r = ui.button("Revert").on_hover_text("Inherited again: what's written here goes");
                            mark(&format!("uiVfxRevert_{}", stack.key()), &r);
                            if r.clicked() {
                                edits.push(Edit::Revert(stack));
                            }
                        }
                        let r = ui.button("Clear").on_hover_text("Nothing in it, and nothing inherited");
                        mark(&format!("uiVfxClear_{}", stack.key()), &r);
                        if r.clicked() {
                            edits.push(Edit::Clear(stack));
                        }
                        ui.end_row();
                    }
                });
                let r = ui.button(format!("Open {shared}")).on_hover_text("The shared emitter itself: what's changed there changes every emitter extending it");
                mark("uiVfxOpenShared", &r);
                if r.clicked() {
                    go = Some(Go::Record(Picked::Emitter(shared.clone())));
                    ui.close();
                }
            });
            mark("uiVfxInherited", &r.response);
        });
        ui.separator();

        let tab = ed.tab;
        let (Some(i), Some(graph)) = (at, graph) else {
            platform::set_hook("vfxedit", ed.picked.as_ref().map_or("", Picked::id));
            platform::set_hook("vfxview", "");
            hint(ui, if ed.picked.is_some() { "That visual effect isn't there any more." } else { "Pick a visual effect above, or open one from the asset browser's Visual effects." });
            if let Some(Go::Record(p)) = go {
                ed.picked = Some(p);
            }
            return;
        };
        // a system's preview, beside the graph or its text: the record as it's been changed here
        let preview = match (&ed.drafts[i].picked, &ed.drafts[i].doc) {
            (Picked::System(id), Doc::System(_)) => Some((id.clone(), ed.drafts[i].doc.text())),
            _ => None,
        };
        if let Some((id, text)) = preview {
            egui::Panel::right(egui::Id::new("vfx-preview")).resizable(true).default_size(270.0).min_size(220.0).show(ui, |ui| {
                egui::ScrollArea::vertical().id_salt("vfx-preview-scroll").show(ui, |ui| self.preview_panel(ui, &id, &text));
            });
        }
        let ed = &mut self.vfx_edit;
        match tab {
            Tab::Json => {
                let now = ed.drafts[i].doc.text();
                let picked = ed.drafts[i].picked.clone();
                // the record as it is, or as typed over it (kept until it's applied or reloaded)
                let typed = ed.json_typed.clone().filter(|(p, ..)| *p == picked);
                let stale = typed.as_ref().is_some_and(|(_, was, _)| *was != now);
                let mut text = typed.as_ref().map_or_else(|| now.clone(), |(.., t)| t.clone());
                hint(ui, "The record as Save would write it, with what's been changed here. Edit it and Apply (Ctrl+Enter), one Undo step; text that can't be read, another id or a new problem is refused.");
                let (mut apply, mut reload) = (false, false);
                ui.horizontal(|ui| {
                    let r = ui.add_enabled(typed.is_some(), egui::Button::new("Apply")).on_hover_text("Read the text back into the record (Ctrl+Enter); Undo takes it back");
                    mark("uiVfxJsonApply", &r);
                    apply = r.clicked();
                    let r = ui.add_enabled(typed.is_some(), egui::Button::new("Reload")).on_hover_text("What's typed dropped: the record as it is");
                    mark("uiVfxJsonReload", &r);
                    reload = r.clicked();
                });
                if stale {
                    warn(ui, "The record changed since this was typed: Apply puts the text over it, Reload shows it as it is now.");
                }
                if let Some(why) = &ed.json_said {
                    warn(ui, &format!("Not applied: {why}"));
                }
                let id = egui::Id::new("vfx-json-text");
                // (taken before the box sees it, or Enter would go into the text too)
                apply |= typed.is_some() && ui.memory(|m| m.has_focus(id)) && ui.input_mut(|inp| inp.consume_key(egui::Modifiers::COMMAND, egui::Key::Enter));
                let changed = egui::ScrollArea::both()
                    .id_salt("vfx-json")
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        let r = ui.add(egui::TextEdit::multiline(&mut text).id(id).code_editor().desired_width(f32::INFINITY));
                        mark("uiVfxJson", &r);
                        r.changed()
                    })
                    .inner;
                if changed {
                    let was = typed.as_ref().map_or_else(|| now.clone(), |(_, was, _)| was.clone());
                    ed.json_typed = Some((picked, was, text.clone()));
                }
                if reload {
                    (ed.json_typed, ed.json_said) = (None, None);
                } else if apply {
                    ed.json_apply(i, &text, &content);
                }
            }
            Tab::Graph => {
                hint(ui, "Changes go into the files with Save (Ctrl+S, or Auto-save), and Publish sends them.");
                if let Some(why) = &ed.said {
                    warn(ui, &format!("Not done: {why}"));
                }
                // the system's user parameters beside the graph; what the check says under it
                if let Doc::System(s) = &ed.drafts[i].doc {
                    let s = s.clone();
                    let typing = &mut ed.typing;
                    egui::Panel::left(egui::Id::new("vfx-params")).resizable(true).default_size(250.0).min_size(200.0).show(ui, |ui| {
                        egui::ScrollArea::vertical().id_salt("vfx-params-scroll").show(ui, |ui| fields.extend(vfx_fields::params(ui, &s, typing)));
                    });
                }
                if !ed.problems.is_empty() {
                    egui::Panel::bottom(egui::Id::new("vfx-problems")).resizable(true).default_size(64.0).show(ui, |ui| {
                        let said = if ed.problems.len() == 1 { "1 problem (on its node, red)".to_string() } else { format!("{} problems (on their nodes, red)", ed.problems.len()) };
                        ui.label(RichText::new(said).strong().color(egui::Color32::from_rgb(230, 110, 100)));
                        egui::ScrollArea::vertical().id_salt("vfx-problems-scroll").show(ui, |ui| {
                            for p in &ed.problems {
                                ui.label(RichText::new(p).size(11.0).color(egui::Color32::from_rgb(240, 150, 140)));
                            }
                        });
                    });
                }
                let (more, drawn) = canvas::show(ui, "vfx-canvas", &graph, &mut ed.view, fits, "uiVfx");
                asked.extend(more);
                // the picked node's fields, over its rows
                let shared: Vec<String> = content.emitters.iter().map(|e| e.id.clone()).collect();
                fields.extend(vfx_fields::node_fields(ui, drawn.rect, &ed.view, &graph, &ed.drafts[i].doc, &ed.drafts[i].place, &shared));
            }
        }
        if asked.iter().any(|a| matches!(a, Intent::Undo | Intent::Redo)) {
            ed.live = None;
        }
        if let Some(to) = ed.handle(i, &graph, asked, edits, &content) {
            go = Some(to);
        }
        // a field's gesture (a drag, typing) is one Undo step: over once nothing's held
        let still = fields.iter().any(|a| a.ongoing) || ui.input(|inp| inp.pointer.any_down());
        for a in fields {
            ed.live_change(i, &graph, a, &content);
        }
        if !still {
            ed.live = None;
        }
        if let Some(to) = go {
            ed.go(i, to, &content);
        }

        let j = ed.draft(&content).unwrap_or(i);
        let d = &ed.drafts[j];
        let shown = vfx_view::view(&d.doc, &d.place, &content);
        ed.view.prune(&shown);
        platform::set_hook("vfxedit", d.picked.id());
        platform::set_hook("vfxview", &match (tab, &d.place) {
            (Tab::Json, _) => "json".to_string(),
            (_, Place::System) => "system".to_string(),
            (_, Place::Emitter(e)) => format!("emitter:{e}"),
        });
        platform::set_hook("vfxnodes", &shown.nodes.len().to_string());
        platform::set_hook("vfxlinks", &shown.links.len().to_string());
        let (back, forward) = d.undo.depths();
        platform::set_hook("vfxundo", &format!("{back},{forward}"));
        platform::set_hook("vfxtext", &hash(&d.doc.text()));
        platform::set_hook("vfxinherit", &vfx_view::inherited_lists(&d.doc, &d.place).iter().map(|s| s.key()).collect::<Vec<_>>().join(","));
        platform::set_hook("vfxsaid", ed.said.as_deref().unwrap_or(""));
        platform::set_hook("vfxproblems", &ed.problems.len().to_string());
        platform::set_hook("vfxproblemtext", &ed.problems.join("\n"));
        platform::set_hook("vfxjsonsaid", ed.json_said.as_deref().unwrap_or(""));
        platform::set_hook("vfxzoom", &format!("{:.2}", ed.view.zoom));
    }

    /// The asset browser's Visual effects: every system and shared emitter, to open in the panel.
    pub(super) fn vfx_table(&mut self, ui: &mut egui::Ui) {
        let content = self.content.clone();
        let filter = self.assets.filter.to_lowercase();
        let space = self.assets.space;
        let keep = |id: &str, name: &str, s: Space| space.is_none_or(|x| x == s) && (filter.is_empty() || id.contains(&filter) || name.to_lowercase().contains(&filter));
        let systems = content.vfx.entries().iter().filter(|e| keep(&e.value.id, &e.value.name, e.space)).map(|e| (Picked::System(e.value.id.clone()), e.value.name.clone(), e.space, format!("{} emitters", e.value.emitters.len())));
        let shared = content.emitters.entries().iter().filter(|e| keep(&e.value.id, &e.value.name, e.space)).map(|e| (Picked::Emitter(e.value.id.clone()), e.value.name.clone(), e.space, "shared emitter".to_string()));
        let rows: Vec<_> = systems.chain(shared).collect();
        platform::set_hook("shown", &rows.iter().map(|r| r.0.id()).collect::<Vec<_>>().join(","));
        if rows.is_empty() {
            hint(ui, if self.assets.space.is_some() { "No visual effects of this space." } else { "No visual effects yet." });
            return;
        }
        hint(ui, "Particle systems (data/vfx/) and the emitters they share (data/emitters/). Open one to see it as a graph or as JSON.");
        let mut open = None;
        egui::Grid::new("vfx-grid").striped(true).num_columns(5).spacing([14.0, 5.0]).show(ui, |ui| {
            for h in ["Name", "Id", "", "What", ""] {
                ui.label(RichText::new(h).strong().size(11.5));
            }
            ui.end_row();
            for (p, name, space, what) in rows {
                ui.label(if name.is_empty() { p.id().to_string() } else { name });
                ui.label(RichText::new(p.id()).monospace().size(11.0).color(egui::Color32::GRAY));
                ui.horizontal(|ui| {
                    badge(ui, space);
                    // changed here since the last save, or by the pull request under review
                    let collection = if matches!(p, Picked::System(_)) { "vfx" } else { "emitters" };
                    if let Some(k) = self.review_kind(collection, p.id()) {
                        let b = super::review::change_badge(ui, k).on_hover_text(self.review_changes(collection, p.id(), "").map(|(_, about)| about).unwrap_or_default());
                        mark(&format!("uiChanged_{collection}_{}", p.id()), &b);
                    }
                });
                ui.label(what);
                let r = ui.button("Open");
                mark(&format!("uiVfxOpen_{}", p.id()), &r);
                if r.clicked() {
                    open = Some(p);
                }
                ui.end_row();
            }
        });
        if let Some(p) = open {
            self.open_vfx(p);
        }
    }
}

/// The grid place in the middle of the canvas as it's seen.
fn canvas_centre(v: &canvas::View) -> [i32; 2] {
    snap((v.size / 2.0 - v.pan) / v.zoom)
}

impl VfxEdits {
    /// The draft of the record picked, made from the content the first time (and again while
    /// nothing's been done to it, so it follows the content); none when there's no such record.
    fn draft(&mut self, content: &Content) -> Option<usize> {
        let p = self.picked.clone()?;
        let now = match &p {
            Picked::System(id) => content.vfx.get(id).cloned().map(Doc::System),
            Picked::Emitter(id) => content.emitters.get(id).cloned().map(Doc::Emitter),
        };
        if let Some(i) = self.drafts.iter().position(|d| d.picked == p) {
            let d = &mut self.drafts[i];
            if let Some(now) = now.filter(|now| d.undo.depths() == (0, 0) && *now != d.doc) {
                d.doc = now;
            }
            return Some(i);
        }
        let doc = now?;
        let place = match &doc {
            Doc::System(_) => Place::System,
            Doc::Emitter(e) => Place::Emitter(e.id.clone()),
        };
        self.drafts.push(Draft { picked: p, doc, undo: UndoStack::default(), place });
        Some(self.drafts.len() - 1)
    }

    /// Whether Back goes anywhere: from an emitter's view to its system's, or to the record
    /// opened before.
    fn can_back(&self, i: usize) -> bool {
        let d = &self.drafts[i];
        matches!((&d.doc, &d.place), (Doc::System(_), Place::Emitter(_))) || !self.trail.is_empty()
    }

    /// What the canvas and the buttons asked of the draft `i`: each change one Undo step (or why
    /// it wasn't made, said); where a double-click goes.
    fn handle(&mut self, i: usize, graph: &Graph, asked: Vec<Intent>, mut edits: Vec<Edit>, content: &Content) -> Option<Go> {
        let mut go = None;
        for a in asked {
            let d = &mut self.drafts[i];
            match a {
                Intent::Undo => {
                    d.undo.undo(&mut d.doc);
                }
                Intent::Redo => {
                    d.undo.redo(&mut d.doc);
                }
                Intent::Open(id) => go = Some(Go::Open(id)),
                a => edits.push(Edit::Canvas(a)),
            }
        }
        for e in edits {
            let note = if let Edit::Canvas(Intent::AddNote(n)) = &e { Some(n.id.clone()) } else { None };
            let d = &mut self.drafts[i];
            match vfx_view::applied(&d.doc, &d.place, graph, &e, content) {
                Ok(Some(next)) => {
                    d.undo.push(std::mem::replace(&mut d.doc, next));
                    self.said = None;
                    if let Some(id) = note {
                        self.view.selected = [Item::Note(id)].into();
                    }
                }
                Ok(None) => {}
                Err(why) => self.said = Some(why),
            }
        }
        go
    }

    /// The JSON tab's text read back into the draft `i` (Apply): one Undo step, or why not (said,
    /// the text kept to be put right).
    fn json_apply(&mut self, i: usize, text: &str, content: &Content) {
        let d = &mut self.drafts[i];
        match vfx_view::json_applied(&d.doc, text, content) {
            Ok(next) => {
                if let Some(next) = next {
                    d.undo.push(std::mem::replace(&mut d.doc, next));
                    self.live = None;
                }
                (self.json_typed, self.json_said) = (None, None);
            }
            Err(why) => self.json_said = Some(why),
        }
    }

    /// A field's change on the draft `i`: the first of its gesture one Undo step, the rest of it
    /// (a drag, typing) going into that step.
    fn live_change(&mut self, i: usize, graph: &Graph, a: vfx_fields::Asked, content: &Content) {
        let d = &mut self.drafts[i];
        match vfx_view::applied(&d.doc, &d.place, graph, &a.edit, content) {
            Ok(Some(next)) => {
                let before = std::mem::replace(&mut d.doc, next);
                if self.live.as_deref() != Some(a.key.as_str()) {
                    d.undo.push(before);
                }
                self.said = None;
            }
            Ok(None) => {}
            Err(why) => self.said = Some(why),
        }
        self.live = a.ongoing.then_some(a.key);
    }

    /// Goes where it was asked from the draft `i`: back; into an emitter's view, a nested
    /// system, the shared emitter a dimmed node is from; another record.
    fn go(&mut self, i: usize, to: Go, content: &Content) {
        let d = &self.drafts[i];
        let here = (d.picked.clone(), d.place.clone());
        let record = match to {
            Go::Back => {
                if let (Doc::System(_), Place::Emitter(_)) = (&d.doc, &d.place) {
                    self.drafts[i].place = Place::System;
                } else if let Some((p, place)) = self.trail.pop() {
                    if let Some(d) = self.drafts.iter_mut().find(|d| d.picked == p) {
                        d.place = place;
                    }
                    self.picked = Some(p);
                }
                return;
            }
            Go::Record(p) => p,
            Go::Open(id) => match (&d.doc, &d.place) {
                (Doc::System(s), Place::System) if s.emitter(&id).is_some() => {
                    self.drafts[i].place = Place::Emitter(id);
                    return;
                }
                (Doc::System(_), Place::System) => match vfx_view::nested_system(&d.doc, &id, content) {
                    Some(sys) => Picked::System(sys),
                    None => return,
                },
                _ if vfx_view::view(&d.doc, &d.place, content).node(&id).is_some_and(|n| n.ghost) => match vfx_view::shared_of(&d.doc, &d.place) {
                    Some(shared) => Picked::Emitter(shared),
                    None => return,
                },
                _ => return,
            },
        };
        if Some(&record) != self.picked.as_ref() {
            self.trail.push(here);
            self.picked = Some(record);
        }
    }

    /// The record shown as it's been changed here (none before its first change).
    pub fn edited(&self) -> Option<Doc> {
        let p = self.picked.as_ref()?;
        self.drafts.iter().find(|d| d.picked == *p && d.undo.depths() != (0, 0)).map(|d| d.doc.clone())
    }

    /// The tests: a change asked of the record shown, as the panel's buttons or canvas ask it.
    #[cfg(test)]
    pub fn test_edit(&mut self, content: &Content, e: Edit) {
        let i = self.draft(content).unwrap();
        let graph = vfx_view::view(&self.drafts[i].doc, &self.drafts[i].place, content);
        self.handle(i, &graph, vec![], vec![e], content);
    }

    /// The tests: the record shown in another of its views.
    #[cfg(test)]
    pub fn test_place(&mut self, place: Place) {
        let p = self.picked.clone();
        if let Some(d) = self.drafts.iter_mut().find(|d| Some(&d.picked) == p.as_ref()) {
            d.place = place;
        }
    }

    /// Whether the canvas has the keyboard (the map's keys wait while it does).
    pub fn canvas_focused(&self, ctx: &egui::Context) -> bool {
        self.open && self.tab == Tab::Graph && ctx.memory(|m| m.focused().is_some())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use content::VfxEmitter;

    fn content() -> Content {
        let mut c = Content::default();
        let shared: VfxEmitter = serde_json::from_value(serde_json::json!({
            "id": "embers", "name": "Embers", "max_particles": 64,
            "particle_update": [{ "id": "drag", "module": "drag" }],
            "renderers": [{ "id": "dots", "type": "sprite" }]
        }))
        .unwrap();
        c.emitters.put(shared, Space::Content);
        let s: content::VfxSystem = serde_json::from_value(serde_json::json!({
            "id": "campfire", "name": "Campfire", "duration": 2.0,
            "user": { "Heat": { "type": "float", "default": 1.0 } },
            "emitters": [
                { "id": "flame", "max_particles": 32, "spawn": [] },
                { "id": "sparks", "extends": "embers" }
            ],
            "layout": { "System": [-4, 2] }
        }))
        .unwrap();
        c.vfx.put(s, Space::Temporary);
        c
    }

    fn frame(ctx: &egui::Context, ed: &mut MapEditor) {
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1200.0, 800.0));
        platform::clear_hooks();
        let mut out = ctx.run_ui(egui::RawInput { screen_rect: Some(screen), ..Default::default() }, |ui| ed.vfx_panel(ui));
        out.textures_delta.clear();
    }

    fn hook(name: &str) -> String {
        platform::hook(name).unwrap_or_default()
    }

    /// What the canvas or the buttons would ask, then a frame.
    fn ask(ctx: &egui::Context, ed: &mut MapEditor, asked: Vec<Intent>, edits: Vec<Edit>) {
        let content = ed.content.clone();
        let v = &mut ed.vfx_edit;
        let i = v.draft(&content).unwrap();
        let graph = vfx_view::view(&v.drafts[i].doc, &v.drafts[i].place, &content);
        if let Some(to) = v.handle(i, &graph, asked, edits, &content) {
            v.go(i, to, &content);
        }
        frame(ctx, ed);
    }

    fn back(ctx: &egui::Context, ed: &mut MapEditor) {
        let content = ed.content.clone();
        let i = ed.vfx_edit.draft(&content).unwrap();
        ed.vfx_edit.go(i, Go::Back, &content);
        frame(ctx, ed);
    }

    #[test]
    fn the_panel_edits_the_record_and_goes_between_its_views() {
        let ctx = egui::Context::default();
        crate::title::install_fonts(&ctx);
        let mut ed = MapEditor::new(Arc::new(content()), None, crate::platform::Files::new("."));
        ed.open_vfx(Picked::System("campfire".into()));
        frame(&ctx, &mut ed);
        frame(&ctx, &mut ed);
        assert_eq!((hook("vfxedit"), hook("vfxview"), hook("vfxnodes"), hook("vfxlinks")), ("campfire".into(), "system".into(), "4".into(), "0".into()));
        assert!(platform::hook("uiVfxNode_flame").is_some() && platform::hook("uiVfxAddEmitter").is_some());
        let first = hook("vfxtext");
        assert!(Arc::ptr_eq(&ed.vfx_played(), &ed.content), "nothing changed: the content as it is");
        // into the sparks' view: all it has is the embers', inherited
        ask(&ctx, &mut ed, vec![Intent::Open("sparks".into())], vec![]);
        assert_eq!(hook("vfxview"), "emitter:sparks");
        assert_eq!(hook("vfxinherit"), "spawn,update,particle_spawn,particle_update,renderers,on");
        assert!(platform::hook("uiVfxAdd").is_some() && platform::hook("uiVfxInherited").is_some());
        // a dimmed node can't be deleted, and the panel says why; overridden it can, each one Undo step
        ask(&ctx, &mut ed, vec![Intent::Delete(vec![Item::Node("particle_update/drag".into())])], vec![]);
        assert_eq!(hook("vfxsaid"), "inherited from embers: override it first");
        ask(&ctx, &mut ed, vec![], vec![Edit::Override(Stack::Lane(VfxLane::ParticleUpdate))]);
        ask(&ctx, &mut ed, vec![Intent::Delete(vec![Item::Node("particle_update/drag".into())])], vec![]);
        assert_eq!((hook("vfxundo"), hook("vfxsaid"), hook("vfxinherit")), ("2,0".into(), String::new(), "spawn,update,particle_spawn,renderers,on".into()));
        assert_ne!(hook("vfxtext"), first);
        // what the preview plays: the record as changed here
        let played = ed.vfx_played();
        assert_eq!(played.vfx.get("campfire").unwrap().emitter("sparks").unwrap().particle_update, Some(vec![]));
        // the JSON tab: the record as changed here
        ed.vfx_edit.tab = Tab::Json;
        frame(&ctx, &mut ed);
        assert_eq!(hook("vfxview"), "json");
        let i = ed.vfx_edit.draft(&ed.content.clone()).unwrap();
        assert!(ed.vfx_edit.drafts[i].doc.text().contains("\"particle_update\": []"));
        ed.vfx_edit.tab = Tab::Graph;
        // a dimmed node double-clicked opens the shared emitter; Back returns, then to the system
        ask(&ctx, &mut ed, vec![Intent::Open("renderers/dots".into())], vec![]);
        assert_eq!((hook("vfxedit"), hook("vfxview"), hook("vfxinherit")), ("embers".into(), "emitter:embers".into(), String::new()));
        back(&ctx, &mut ed);
        assert_eq!((hook("vfxedit"), hook("vfxview"), hook("vfxundo")), ("campfire".into(), "emitter:sparks".into(), "2,0".into()), "the draft kept, and its view");
        back(&ctx, &mut ed);
        assert_eq!(hook("vfxview"), "system");
        // undone: the record as it came
        ask(&ctx, &mut ed, vec![Intent::Undo, Intent::Undo], vec![]);
        assert_eq!((hook("vfxtext"), hook("vfxundo")), (first, "0,2".to_string()));
        // a new emitter, in the system's view
        ask(&ctx, &mut ed, vec![], vec![Edit::AddEmitter]);
        assert_eq!(hook("vfxnodes"), "5");
    }

    #[test]
    fn the_asset_browser_lists_both_spaces_and_opens_one() {
        let ctx = egui::Context::default();
        crate::title::install_fonts(&ctx);
        let mut ed = MapEditor::new(Arc::new(content()), None, crate::platform::Files::new("."));
        let table = |ed: &mut MapEditor, events: Vec<egui::Event>| {
            let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1200.0, 800.0));
            platform::clear_hooks();
            let mut out = ctx.run_ui(egui::RawInput { events, screen_rect: Some(screen), ..Default::default() }, |ui| ed.vfx_table(ui));
            out.textures_delta.clear();
        };
        table(&mut ed, vec![]);
        assert_eq!(platform::hook("shown").as_deref(), Some("campfire,embers"));
        ed.assets.space = Some(Space::Content);
        table(&mut ed, vec![]);
        assert_eq!(platform::hook("shown").as_deref(), Some("embers"));
        let (x, y) = platform::hook("uiVfxOpen_embers").unwrap().split_once(',').map(|(x, y)| (x.parse().unwrap(), y.parse().unwrap())).unwrap();
        let pos = egui::pos2(x, y);
        let button = |pressed| egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE };
        table(&mut ed, vec![egui::Event::PointerMoved(pos), button(true)]);
        table(&mut ed, vec![button(false)]);
        assert_eq!(ed.vfx_edit.picked, Some(Picked::Emitter("embers".into())));
        assert!(ed.vfx_edit.open);
    }

    /// The JSON tab's text read back (Apply): one Undo step, undone to the same bytes; text that
    /// isn't the record's JSON, another id or a new problem refused, the record unchanged.
    #[test]
    fn the_json_tab_applies_its_text_as_one_undo_step() {
        let ctx = egui::Context::default();
        crate::title::install_fonts(&ctx);
        let mut ed = MapEditor::new(Arc::new(content()), None, crate::platform::Files::new("."));
        ed.open_vfx(Picked::System("campfire".into()));
        ed.vfx_edit.tab = Tab::Json;
        frame(&ctx, &mut ed);
        frame(&ctx, &mut ed);
        assert!(platform::hook("uiVfxJsonApply").is_some() && platform::hook("uiVfxJson").is_some());
        let content = ed.content.clone();
        let i = ed.vfx_edit.draft(&content).unwrap();
        let before = ed.vfx_edit.drafts[i].doc.text();
        let with = |f: &dyn Fn(&mut serde_json::Value)| {
            let mut v: serde_json::Value = serde_json::from_str(&before).unwrap();
            f(&mut v);
            v.to_string()
        };
        let renamed = with(&|v| v["id"] = serde_json::json!("bonfire"));
        let wrong_lane = with(&|v| v["emitters"][0]["spawn"] = serde_json::json!([{ "module": "drag" }]));
        for (text, says) in [("{ \"id\": ".to_string(), "line 1"), (renamed, "its id is campfire"), (wrong_lane, "drag")] {
            ed.vfx_edit.json_apply(i, &text, &content);
            let said = ed.vfx_edit.json_said.clone().unwrap_or_default();
            assert!(said.contains(says), "{said}");
            assert_eq!((ed.vfx_edit.drafts[i].doc.text(), ed.vfx_edit.drafts[i].undo.depths()), (before.clone(), (0, 0)), "nothing changed");
        }
        // applied: one Undo step; undone, the same bytes; the same text again: nothing to apply
        ed.vfx_edit.json_apply(i, &with(&|v| v["duration"] = serde_json::json!(3.5)), &content);
        assert_eq!(ed.vfx_edit.json_said, None);
        assert!(ed.vfx_edit.drafts[i].doc.text().contains("\"duration\": 3.5"));
        assert_eq!(ed.vfx_edit.drafts[i].undo.depths(), (1, 0));
        let d = &mut ed.vfx_edit.drafts[i];
        d.undo.undo(&mut d.doc);
        assert_eq!(ed.vfx_edit.drafts[i].doc.text(), before);
        ed.vfx_edit.json_apply(i, &before, &content);
        assert_eq!((ed.vfx_edit.json_said.clone(), ed.vfx_edit.drafts[i].undo.depths()), (None, (0, 1)));
    }
}
