//! The asset browser: every prop of both spaces as a detailed list (name, id, GAME or
//! TEMPORARY, category, size, model, what it does, folders), by folder ("Buildings/Inside",
//! "Nature"...), and the creatures under Creatures (whether they're toon). A row dragged onto a folder puts the prop in it too (a prop can be in
//! several); a folder chip's × takes it out. A row clicked is what the Place tool puts down,
//! or, while a building is designed, what goes inside or outside it (if it's in that
//! folder). Files dropped on the window (.glb or .gltf, from Blender or anywhere) become
//! props in the folder they're dropped on: on the desktop written to content/ (or
//! temporary/) at once, in the browser kept until saved (downloaded); pictures dropped while
//! the Requests window is open go to it (`requests.rs`). On the desktop the
//! props' records and models on disk are watched: what changes there (the Blender add-on's
//! "Add to project", an edit) shows at once.

use std::collections::BTreeSet;
use std::sync::Arc;

use content::{Creature, Prop, Space, INSIDE, OUTSIDE};
use egui::{Color32, RichText, Sense};
use world::gltf_in::load_model;

use super::build::Clicks;
use super::{badge, hint, mark, requests, review, section, swatch, MapEditor};
use crate::platform::{self, Dropped};

/// What a prop can be, as the category picker lists them: a type, its sub-types (as the Model
/// requests' kinds and varieties go: a character or a creature; the environment's flora,
/// grass, flower, tree and rock; a building's pieces; props).
const CATEGORY_GROUPS: [(&str, &[&str]); 4] = [
    ("Characters", &["character", "creature"]),
    ("Environment", &["flora", "grass", "flower", "tree", "rock"]),
    ("Buildings", &["door", "window", "wall", "pillar", "floor", "roof", "railing", "stairs", "wall_decoration"]),
    ("Props", &["decoration", "furniture", "container", "fence", "ramp", "sign", "light", "other"]),
];

/// Whether a category is a character's (or a creature's): what can move freely.
fn is_character(category: &str) -> bool {
    matches!(category, "character" | "creature")
}

/// The category picked: a dropdown of the types and their sub-types, a search field pinned at
/// its top (focused as it opens; typing narrows the list to what matches, in the type's name
/// or the category's). `search` and `open` are the picker's state (the search typed, which
/// picker is open). Whether `category` changed.
fn category_picker(ui: &mut egui::Ui, salt: (&str, &str), category: &mut String, search: &mut String, open: &mut Option<egui::Id>, name: &str) -> bool {
    let id = egui::Id::new(("category-picker", salt));
    let before = category.clone();
    let r = egui::ComboBox::from_id_salt(salt)
        .selected_text(category.as_str())
        .width(130.0)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .show_ui(ui, |ui| {
            let fresh = *open != Some(id);
            if fresh {
                *open = Some(id);
                search.clear();
            }
            ui.set_min_width(190.0);
            let field = ui.add(egui::TextEdit::singleline(search).hint_text("Search").desired_width(f32::INFINITY));
            mark("uiCategorySearch", &field);
            if fresh {
                field.request_focus();
            }
            let wanted = search.trim().to_lowercase();
            let mut any = false;
            for (group, members) in CATEGORY_GROUPS {
                let whole = wanted.is_empty() || group.to_lowercase().contains(&wanted);
                let shown: Vec<&str> = members.iter().copied().filter(|m| whole || m.replace('_', " ").contains(&wanted) || m.contains(&wanted)).collect();
                if shown.is_empty() {
                    continue;
                }
                any = true;
                ui.add_space(3.0);
                ui.label(RichText::new(group).size(10.5).color(Color32::from_gray(140)));
                for m in shown {
                    let r = ui.selectable_label(category == m, format!("    {}", m.replace('_', " ")));
                    mark(&format!("uiCategory_{m}"), &r);
                    if r.clicked() {
                        *category = m.to_string();
                        ui.close();
                    }
                }
            }
            if !any {
                hint(ui, "Nothing of that name.");
            }
        });
    mark(name, &r.response);
    if r.inner.is_none() && *open == Some(id) {
        *open = None;
    }
    *category != before
}

/// A prop given a category: made to lie along ramps when it's "ramp" (as it was, or the
/// usual way), and no longer when it's another.
fn recategorized(q: &mut Prop, category: String) {
    // (free movement is a character's)
    if !is_character(&category) {
        q.free_move = false;
    }
    if category == "ramp" {
        q.ramp.get_or_insert_with(content::RampFit::default);
    } else if q.category == "ramp" {
        q.ramp = None;
    }
    q.category = category;
}

/// "#rrggbb" as bytes (magenta when it isn't one).
fn hex_rgb(hex: &str) -> [u8; 3] {
    let v = u32::from_str_radix(hex.trim_start_matches('#'), 16).unwrap_or(0xff00ff);
    [(v >> 16) as u8, (v >> 8) as u8, v as u8]
}

/// The toon tag of a model a request made (and of the creature it stands for): lit and locked,
/// the game drawing it toon as it draws everything toon (requests.md, "The toon look").
const MADE_TOON: &str = "Made by a model request: always drawn with the game's toon look, the same light steps and ink lines as everything toon (Post-processing sets them)";

/// A change to a prop, made once the list is drawn.
type Change = Box<dyn FnOnce(&mut Prop)>;
/// A change to an item, made once the list is drawn.
type ItemChange = Box<dyn FnOnce(&mut content::Item)>;

/// Where dropped files go when no folder is shown.
const IMPORTED: &str = "Imported";

/// The folder row that shows the creatures instead of props.
const CREATURES: &str = "Creatures";
/// Where the creatures' models go (props of the creature category: each a creature's `prop`).
const CREATURE_MODELS: &str = "Creatures/Models";

/// The button in the asset browser's top line that shows the items (their category, cost and
/// where they come from) instead of props: not a folder of props, nothing is dragged or
/// dropped on it.
const ITEMS: &str = "Items";

/// The same for the visual effects (particle systems and shared emitters), each opened in the
/// Visual effects panel.
const VFX: &str = "#vfx";

/// The content check's words on items and drops (`Content::validate`, the same lines the
/// `content` tool prints): every item, the world's Bag and only the creatures that drop
/// something, so the maps aren't checked each time.
fn drop_problems(content: &content::Content) -> Vec<String> {
    let mut slim = content::Content { items: content.items.clone(), settings: content.settings.clone(), ..Default::default() };
    for e in content.creatures.entries().iter().filter(|e| !e.value.drops.is_empty()) {
        slim.creatures.put(e.value.clone(), e.space);
    }
    slim.validate().into_iter().filter(|p| p.starts_with("items/") || p.contains(": drops \"")).collect()
}

/// A problem as the content check says it, in red.
fn problem(ui: &mut egui::Ui, text: &str) {
    ui.label(RichText::new(text).size(11.0).color(Color32::from_rgb(255, 110, 100)));
}

/// The folder of what the pull request under review changes (a review's only).
const REVIEWED: &str = "#review";

#[derive(Default)]
pub(super) struct Assets {
    pub open: bool,
    /// the folder shown (None: all of them)
    pub folder: Option<String>,
    pub filter: String,
    /// folders made here that nothing is in yet
    pub made: BTreeSet<String>,
    pub new_folder: String,
    /// props changed here and not saved yet
    pub dirty: BTreeSet<String>,
    /// creatures changed here and not saved yet
    pub creatures_dirty: BTreeSet<String>,
    /// items changed here and not saved yet
    pub items_dirty: BTreeSet<String>,
    /// the creature whose drops are being edited (the Drops window)
    pub drops_edit: Option<String>,
    /// the content check's words on items and drops, and the content they're of
    checked: Option<(Arc<content::Content>, Arc<Vec<String>>)>,
    /// a prop being renamed (the Rename dialog)
    pub renaming: Option<Renaming>,
    /// a prop being deleted (the Delete dialog)
    pub deleting: Option<Deleting>,
    /// where dropped files go: temporary/ (placeholders, never committed), else content/
    pub to_temporary: bool,
    /// the assets shown: the game's own, the temporary ones, or both (None)
    pub space: Option<Space>,
    /// the category picker's search, and which picker is open
    pub category_search: String,
    pub category_open: Option<egui::Id>,
    /// files dropped, read (in the browser, when the page has read them)
    dropped: Dropped,
    /// the folder they were dropped on
    drop_to: String,
    /// the folder rows on screen (to drop on)
    rows: Vec<(String, egui::Rect)>,
    /// files hovering over the window
    hovering: bool,
    /// the prop whose light is being edited
    light_edit: Option<String>,
    /// models dropped in the browser (their paths in the project, bytes): saved with the
    /// records
    #[cfg(target_arch = "wasm32")]
    new_models: Vec<(String, Vec<u8>)>,
    /// the desktop: the props' records and models on disk, as last seen
    #[cfg(not(target_arch = "wasm32"))]
    seen: Vec<(std::path::PathBuf, std::time::SystemTime)>,
    #[cfg(not(target_arch = "wasm32"))]
    next_look: f64,
}

impl Assets {
    /// How many records wait to be saved.
    pub fn changed(&self) -> usize {
        self.dirty.len() + self.creatures_dirty.len() + self.items_dirty.len()
    }
}

/// A prop being renamed (the Rename dialog): which, what it was called, its name and id as
/// typed, and what went wrong with the last try.
#[derive(Clone, Debug, Default)]
pub(super) struct Renaming {
    pub id: String,
    pub was: String,
    pub name: String,
    pub new_id: String,
    pub trouble: String,
}

impl Renaming {
    fn of(p: &Prop) -> Renaming {
        Renaming { id: p.id.clone(), was: p.name.clone(), name: p.name.clone(), new_id: p.id.clone(), trouble: String::new() }
    }
}

/// A prop being deleted (the Delete dialog): which, its name, where it's named, its model's
/// file if it has one and whether that goes too.
#[derive(Clone, Debug, Default)]
pub(super) struct Deleting {
    pub id: String,
    pub name: String,
    pub uses: content::delete::Uses,
    pub model: Option<String>,
    pub model_too: bool,
}

impl Deleting {
    fn of(p: &Prop, content: &content::Content) -> Deleting {
        // (its model's file goes with it when it's named after it: the usual way)
        let model = p.model.clone();
        let own = model.as_deref().is_some_and(|m| m.rsplit('/').next().and_then(|f| f.rsplit_once('.')).is_some_and(|(stem, _)| stem == p.id));
        Deleting { id: p.id.clone(), name: p.name.clone(), uses: content.uses_of_prop(&p.id), model, model_too: own }
    }
}

/// In the folder, or one inside it.
fn in_folder(p: &Prop, folder: &str) -> bool {
    p.folders().iter().any(|f| f == folder || f.strip_prefix(folder).map(|r| r.starts_with('/')).unwrap_or(false))
}

/// A file name made into an id: lowercase letters, digits and _.
pub(super) fn slug(name: &str) -> String {
    let mut out = String::new();
    for c in name.chars().flat_map(char::to_lowercase) {
        if c.is_ascii_alphanumeric() {
            out.push(c);
        } else if !out.ends_with('_') {
            out.push('_');
        }
    }
    out.trim_matches('_').to_string()
}

/// A file name made into a name: "stone_well-2" -> "Stone well 2".
pub(super) fn title(stem: &str) -> String {
    let words = stem.replace(['_', '-', '.'], " ");
    let words = words.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut c = words.chars();
    match c.next() {
        Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
        None => "Model".into(),
    }
}

fn category_for(folder: &str) -> &'static str {
    if folder.starts_with(INSIDE) {
        "furniture"
    } else if folder.starts_with("Nature") {
        "flora"
    } else if folder.starts_with("Characters") {
        "character"
    } else if folder.starts_with(CREATURES) {
        "creature"
    } else {
        "decoration"
    }
}

impl MapEditor {
    /// Every folder: the props', the ones made here and the building ones, with their
    /// parents ("Buildings" for "Buildings/Inside").
    fn asset_folders(&self) -> Vec<String> {
        let mut leaves: BTreeSet<String> = self.assets.made.clone();
        leaves.insert(INSIDE.into());
        leaves.insert(OUTSIDE.into());
        leaves.insert(CREATURES.into());
        for p in self.content.props.iter() {
            leaves.extend(p.folders());
        }
        let mut all = BTreeSet::new();
        for f in leaves {
            let mut path = String::new();
            for part in f.split('/') {
                if !path.is_empty() {
                    path.push('/');
                }
                path.push_str(part);
                all.insert(path.clone());
            }
        }
        all.into_iter().collect()
    }

    /// Changes a prop where it is (its space), to save later.
    fn change_prop(&mut self, id: &str, change: impl FnOnce(&mut Prop)) {
        let Some(e) = self.content.props.entry(id) else { return };
        let (mut p, space) = (e.value.clone(), e.space);
        change(&mut p);
        let was = self.content.props.get(id).unwrap();
        if &p == was {
            return;
        }
        if p.toon != was.toon {
            // drawn another way: wherever it stands
            self.need_props = true;
            self.need_trees = true;
            self.need_buildings = true;
            self.extra_changed = true;
        }
        let mut c = (*self.content).clone();
        c.props.put(p, space);
        self.content = Arc::new(c);
        self.assets.dirty.insert(id.to_string());
        self.blocked = None;
        self.swimmable = None;
        self.sea_field = None;
    }

    /// Changes a creature where it is (its space), to save later.
    fn change_creature(&mut self, id: &str, change: impl FnOnce(&mut Creature)) {
        let Some(e) = self.content.creatures.entry(id) else { return };
        let (mut cr, space) = (e.value.clone(), e.space);
        change(&mut cr);
        if &cr == self.content.creatures.get(id).unwrap() {
            return;
        }
        let mut c = (*self.content).clone();
        c.creatures.put(cr, space);
        self.content = Arc::new(c);
        self.assets.creatures_dirty.insert(id.to_string());
    }

    /// Changes an item where it is (its space), to save later.
    fn change_item(&mut self, id: &str, change: impl FnOnce(&mut content::Item)) {
        let Some(e) = self.content.items.entry(id) else { return };
        let (mut item, space) = (e.value.clone(), e.space);
        change(&mut item);
        if &item == self.content.items.get(id).unwrap() {
            return;
        }
        let mut c = (*self.content).clone();
        c.items.put(item, space);
        self.content = Arc::new(c);
        self.assets.items_dirty.insert(id.to_string());
    }

    /// The content check's words on items and drops, for the content as it is now (worked out
    /// again only when it's changed).
    fn drop_checked(&mut self) -> Arc<Vec<String>> {
        match &self.assets.checked {
            Some((at, lines)) if Arc::ptr_eq(at, &self.content) => lines.clone(),
            _ => {
                let lines = Arc::new(drop_problems(&self.content));
                self.assets.checked = Some((self.content.clone(), lines.clone()));
                lines
            }
        }
    }

    /// A creature record for every prop of the creature category that has none (a model made
    /// by a request of the creature variety, or dropped on Creatures): named as the prop, its
    /// model standing for it on the map, as tall as it, drawn toon (its stats to fill in), in
    /// the prop's space, to save with the rest. The ids made.
    pub(super) fn ensure_creatures(&mut self) -> Vec<String> {
        let content = self.content.clone();
        let mut made = vec![];
        for e in content.props.entries() {
            let p = &e.value;
            if p.category != "creature" || content.creatures.contains(&p.id) {
                continue;
            }
            let c = Creature { id: p.id.clone(), name: p.name.clone(), prop: Some(p.id.clone()), body: content::Body { height_m: p.height, ..Default::default() }, toon: true, ..Default::default() };
            let mut all = (*self.content).clone();
            all.creatures.put(c, e.space);
            self.content = Arc::new(all);
            self.assets.creatures_dirty.insert(p.id.clone());
            made.push(p.id.clone());
        }
        if !made.is_empty() {
            let plural = if made.len() == 1 { "" } else { "s" };
            self.status = format!("A creature record made for {} (its stats to fill in): under Creatures, and in the zones' pools", made.join(", ")).replace("record made", &format!("record{plural} made"));
        }
        made
    }

    pub(super) fn add_to_folder(&mut self, id: &str, folder: &str) {
        if !self.content.props.contains(id) {
            return;
        }
        self.change_prop(id, |p| {
            let mut f = p.folders();
            if !f.iter().any(|x| x == folder) {
                f.push(folder.to_string());
            }
            p.folders = f;
        });
        self.assets.made.remove(folder);
        self.status = format!("{id} is in {folder} too");
    }

    fn take_from_folder(&mut self, id: &str, folder: &str) {
        self.change_prop(id, |p| {
            let mut f = p.folders();
            f.retain(|x| x != folder);
            if !f.is_empty() {
                p.folders = f;
            }
        });
    }

    /// A prop picked in the browser: what the Place tool puts down, and while a building is
    /// designed, what goes inside or outside it (if it's in that folder).
    pub(super) fn use_prop(&mut self, id: &str) {
        self.prop = Some(id.to_string());
        let Some(p) = self.content.props.get(id).cloned() else { return };
        let Some(d) = self.draft.as_mut() else { return };
        let folders = p.folders();
        match d.clicks {
            Clicks::Inside if folders.iter().any(|f| f == INSIDE) => d.inside_prop = Some(id.to_string()),
            Clicks::Outside if folders.iter().any(|f| f == OUTSIDE) => d.outside_prop = Some(id.to_string()),
            Clicks::Inside => self.status = format!("{} isn't in {INSIDE}: drag its row onto that folder first", p.name),
            Clicks::Outside => self.status = format!("{} isn't in {OUTSIDE}: drag its row onto that folder first", p.name),
            _ => {}
        }
    }

    // ------------------------------------------------------------ the panel

    /// The Rename dialog (a prop's name and its id), while one is open: Rename does it
    /// (`rename_prop`: an id change writes everything it touches at once), Cancel or a click
    /// outside closes it; what went wrong stays in it.
    pub(super) fn rename_window(&mut self, ctx: &egui::Context) {
        let Some(mut r) = self.assets.renaming.clone() else { return };
        let mut done: Option<bool> = None;
        let taken = r.new_id.trim() != r.id && self.content.props.contains(r.new_id.trim());
        let modal = egui::Modal::new(egui::Id::new("editor-rename")).frame(crate::title::dialog_frame()).show(ctx, |ui| {
            ui.set_width(400.0);
            ui.label(RichText::new(format!("Rename {}", r.was)).size(18.0).strong());
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.label("Name");
                let name = ui.add(egui::TextEdit::singleline(&mut r.name).desired_width(f32::INFINITY));
                mark("uiRenameName", &name);
            });
            ui.horizontal(|ui| {
                ui.label("Id");
                let id = ui.add(egui::TextEdit::singleline(&mut r.new_id).font(egui::TextStyle::Monospace).desired_width(f32::INFINITY));
                mark("uiRenameId", &id);
            });
            hint(ui, "The id names its record (data/props/<id>.json) and its model's file when that's named after it; every map, template and terrain naming it follows. An id change writes all of it at once.");
            if taken {
                super::warn(ui, &format!("{} is a prop already", r.new_id.trim()));
            } else if !r.new_id.trim().is_empty() && !content::rename::id_ok(r.new_id.trim()) {
                super::warn(ui, "An id is lowercase letters, digits, _ and -");
            }
            if !r.trouble.is_empty() {
                super::warn(ui, &r.trouble);
            }
            ui.add_space(6.0);
            let changed = r.new_id.trim() != r.id || r.name.trim() != r.was;
            let ok = changed && !r.name.trim().is_empty() && content::rename::id_ok(r.new_id.trim()) && !taken;
            ui.horizontal(|ui| {
                let go = ui.add_enabled(ok, egui::Button::new("Rename"));
                mark("uiRenameOk", &go);
                if go.clicked() {
                    done = Some(true);
                }
                let cancel = ui.button("Cancel");
                mark("uiRenameCancel", &cancel);
                if cancel.clicked() {
                    done = Some(false);
                }
            });
        });
        if modal.should_close() {
            done = Some(false);
        }
        match done {
            Some(true) => {
                let (old, name, new) = (r.id.clone(), r.name.trim().to_string(), r.new_id.trim().to_string());
                if self.rename_prop(&old, &name, &new) {
                    self.assets.renaming = None;
                } else {
                    r.trouble = self.status.clone();
                    self.assets.renaming = Some(r);
                }
            }
            Some(false) => self.assets.renaming = None,
            None => self.assets.renaming = Some(r),
        }
    }

    /// The prop `old` called `name` and, when `new` differs, renamed `new` wherever it's
    /// named (`content::rename`): its record written under its new id and the old one
    /// removed, its model's file moved when it was named after it, the maps, templates and
    /// terrains naming it written at once; the open map, the picked prop and the models
    /// loaded follow. Whether it was done (the status line says what was, or what went wrong:
    /// nothing changed then).
    pub(super) fn rename_prop(&mut self, old: &str, name: &str, new: &str) -> bool {
        if self.review.is_some() {
            self.status = "Reviewing a pull request: nothing is renamed".into();
            return false;
        }
        let (name, new) = (name.trim(), new.trim());
        if name.is_empty() {
            self.status = "Not renamed: a prop needs a name".into();
            return false;
        }
        if new == old {
            self.change_prop(old, |p| p.name = name.to_string());
            self.status = format!("{old} is called {name}");
            return true;
        }
        let mut c = (*self.content).clone();
        let r = match c.rename_prop(old, new) {
            Ok(r) => r,
            Err(e) => {
                self.status = format!("Not renamed: {e}");
                return false;
            }
        };
        c.sort();
        self.content = Arc::new(c);
        self.change_prop(new, |p| p.name = name.to_string());
        // the open map is the editor's own copy
        let mut map_changed = false;
        for p in self.map.props.iter_mut().filter(|p| p.prop == old) {
            p.prop = new.to_string();
            map_changed = true;
        }
        for t in self.map.tree_areas.iter_mut().flat_map(|a| a.trees.iter_mut()).filter(|t| *t == old) {
            *t = new.to_string();
            map_changed = true;
        }
        let (was, is) = (format!("prop:{old}"), format!("prop:{new}"));
        for a in self.map.actors.iter_mut().filter(|a| a.look == was) {
            a.look = is.clone();
            map_changed = true;
        }
        if map_changed {
            self.dirty = true;
        }
        // whoever held its id
        if self.prop.as_deref() == Some(old) {
            self.prop = Some(new.to_string());
        }
        if let Some(d) = self.draft.as_mut() {
            for held in [&mut d.inside_prop, &mut d.outside_prop] {
                if held.as_deref() == Some(old) {
                    *held = Some(new.to_string());
                }
            }
        }
        self.assets.dirty.remove(old);
        self.assets.dirty.insert(new.to_string());
        if let Some(m) = self.models.remove(old) {
            self.models.insert(new.to_string(), m);
        }
        if self.model_failed.remove(old) {
            self.model_failed.insert(new.to_string());
        }
        self.skinned_sent.remove(old);
        self.need_props = true;
        self.need_trees = true;
        self.need_buildings = true;
        self.extra_changed = true;
        self.blocked = None;
        self.swimmable = None;
        self.sea_field = None;
        // the files: the old record gone, the model moved, whatever else names it written
        let mut said = vec![format!("{old} is {new} now")];
        let mut written = 0;
        let others: Vec<String> = r.maps.iter().filter(|m| **m != self.map.id).cloned().collect();
        let content = self.content.clone();
        #[cfg(not(target_arch = "wasm32"))]
        {
            let root = std::path::PathBuf::from(std::env::var("GAME_ROOT").unwrap_or_else(|_| ".".into()));
            let _ = std::fs::remove_file(root.join(r.space.dir()).join("data").join("props").join(format!("{old}.json")));
            if let Some((from, to)) = &r.model {
                let (a, b) = (r.space.asset(from), r.space.asset(to));
                match std::fs::rename(root.join(&a), root.join(&b)) {
                    Ok(_) => said.push(format!("its model moved to {b}")),
                    Err(e) => {
                        // (it stays where it was, and the record says so)
                        self.change_prop(new, |p| p.model = Some(from.clone()));
                        said.push(format!("its model stays at {a} ({e})"));
                    }
                }
                self.files.forget(&a);
            }
            for e in others.iter().filter_map(|id| content.maps.entry(id)) {
                match content::disk::save(&root, e.space, &e.value) {
                    Ok(_) => written += 1,
                    Err(e) => said.push(e),
                }
            }
            for e in r.templates.iter().filter_map(|id| content.templates.entry(id)) {
                match content::disk::save(&root, e.space, &e.value) {
                    Ok(_) => written += 1,
                    Err(e) => said.push(e),
                }
            }
            for e in r.terrains.iter().filter_map(|id| content.terrains.entry(id)) {
                match content::disk::save(&root, e.space, &e.value) {
                    Ok(_) => written += 1,
                    Err(e) => said.push(e),
                }
            }
            self.assets.seen = snapshot(&root);
        }
        #[cfg(target_arch = "wasm32")]
        {
            use super::saving::{browser_save, browser_save_record, keeps};
            if keeps() {
                crate::keep::keep_removed(&format!("{}/data/props/{old}.json", r.space.dir()));
            }
            if let Some((from, to)) = &r.model {
                let (a, b) = (r.space.asset(from), r.space.asset(to));
                // dropped and not saved yet: saved under its new name
                for (path, _) in self.assets.new_models.iter_mut().filter(|(p, _)| *p == a) {
                    *path = b.clone();
                }
                if let Some(bytes) = self.files.peek(&a) {
                    let file = b.rsplit('/').next().unwrap_or(&b).to_string();
                    match browser_save(&b, &file, (*bytes).clone(), "model/gltf-binary") {
                        Ok(_) => {
                            if keeps() {
                                crate::keep::keep_removed(&a);
                            }
                            said.push(format!("its model moved to {b}"));
                        }
                        Err(e) => said.push(e),
                    }
                    self.files.insert(&b, (*bytes).clone());
                }
            }
            for e in others.iter().filter_map(|id| content.maps.entry(id)) {
                match browser_save_record(e.space, &e.value, &format!("{}.json", e.value.id)) {
                    Ok(_) => written += 1,
                    Err(e) => said.push(e),
                }
            }
            for e in r.templates.iter().filter_map(|id| content.templates.entry(id)) {
                match browser_save_record(e.space, &e.value, &format!("{}.json", e.value.id)) {
                    Ok(_) => written += 1,
                    Err(e) => said.push(e),
                }
            }
            for e in r.terrains.iter().filter_map(|id| content.terrains.entry(id)) {
                match browser_save_record(e.space, &e.value, &format!("{}.json", e.value.id)) {
                    Ok(_) => written += 1,
                    Err(e) => said.push(e),
                }
            }
        }
        // what was written is saved now; its record under its new id, with whatever else
        // waits; the map when it names it
        self.note_saved_records("maps", &others);
        self.note_saved_records("templates", &r.templates);
        self.note_saved_records("terrains", &r.terrains);
        self.note_saved_removed("props", old);
        self.save_some(map_changed);
        if written > 0 {
            said.push(format!("{written} other record{} written", if written == 1 { "" } else { "s" }));
        }
        if !self.status.is_empty() {
            said.push(std::mem::take(&mut self.status));
        }
        self.status = said.join(" · ");
        platform::set_hook("renamed", &format!("{old}->{new}"));
        true
    }

    /// The Delete dialog (a prop and every use of it), while one is open: what deleting it
    /// means (where it's named), its model's file too or not, Delete does it at once
    /// (`delete_prop`), Cancel or a click outside closes it; what went wrong stays in it.
    pub(super) fn delete_window(&mut self, ctx: &egui::Context) {
        let Some(mut d) = self.assets.deleting.clone() else { return };
        let mut done: Option<bool> = None;
        let modal = egui::Modal::new(egui::Id::new("editor-delete")).frame(crate::title::dialog_frame()).show(ctx, |ui| {
            ui.set_width(400.0);
            ui.label(RichText::new(format!("Delete {}?", d.name)).size(18.0).strong());
            ui.add_space(6.0);
            let uses = d.uses.text();
            if uses.is_empty() {
                hint(ui, "It's named nowhere: its record goes, and that's all.");
            } else {
                super::warn(ui, &format!("It's {uses}: all of that goes with it (an actor that looked like it looks like nothing), written at once."));
            }
            if let Some(m) = &d.model {
                ui.add_space(4.0);
                let tick = ui.checkbox(&mut d.model_too, format!("Its model's file too ({m})")).on_hover_text("Off, the file stays where it is for another prop to use");
                mark("uiDeleteModel", &tick);
            }
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                let go = ui.add(egui::Button::new(RichText::new("Delete").color(Color32::from_rgb(255, 170, 160))));
                mark("uiDeleteOk", &go);
                if go.clicked() {
                    done = Some(true);
                }
                let cancel = ui.button("Cancel");
                mark("uiDeleteCancel", &cancel);
                if cancel.clicked() {
                    done = Some(false);
                }
            });
        });
        if modal.should_close() {
            done = Some(false);
        }
        match done {
            Some(true) => {
                let (id, model_too) = (d.id.clone(), d.model_too);
                self.delete_prop(&id, model_too);
                self.assets.deleting = None;
            }
            Some(false) => self.assets.deleting = None,
            None => self.assets.deleting = Some(d),
        }
    }

    /// The prop `id` deleted everywhere it's named (`content::delete`): its record removed, its
    /// model's file too when asked, the maps, templates and terrains that named it written
    /// at once (the map open saved when it did); whatever held it lets go. Whether it was
    /// done (the status line says what was, or what went wrong: nothing changed then).
    pub(super) fn delete_prop(&mut self, id: &str, model_too: bool) -> bool {
        if self.review.is_some() {
            self.status = "Reviewing a pull request: nothing is deleted".into();
            return false;
        }
        let mut c = (*self.content).clone();
        let d = match c.delete_prop(id) {
            Ok(d) => d,
            Err(e) => {
                self.status = format!("Not deleted: {e}");
                return false;
            }
        };
        self.content = Arc::new(c);
        // the open map is the editor's own copy
        let look = format!("prop:{id}");
        let before = (self.map.props.len(), self.map.tree_areas.iter().map(|a| a.trees.len()).sum::<usize>(), self.map.actors.iter().filter(|a| a.look == look).count());
        self.map.props.retain(|p| p.prop != id);
        for a in self.map.tree_areas.iter_mut() {
            a.trees.retain(|t| t != id);
        }
        for a in self.map.actors.iter_mut().filter(|a| a.look == look) {
            a.look = String::new();
        }
        let map_changed = before != (self.map.props.len(), self.map.tree_areas.iter().map(|a| a.trees.len()).sum::<usize>(), 0);
        if map_changed {
            self.dirty = true;
            self.selected = None;
        }
        // whatever held it
        if self.prop.as_deref() == Some(id) {
            self.prop = None;
        }
        if let Some(dr) = self.draft.as_mut() {
            for held in [&mut dr.inside_prop, &mut dr.outside_prop] {
                if held.as_deref() == Some(id) {
                    *held = None;
                }
            }
        }
        self.assets.dirty.remove(id);
        self.models.remove(id);
        self.model_failed.remove(id);
        self.skinned_sent.remove(id);
        self.need_props = true;
        self.need_trees = true;
        self.need_buildings = true;
        self.extra_changed = true;
        self.blocked = None;
        self.swimmable = None;
        self.sea_field = None;
        // the files: the record gone, its model when asked, whatever else named it written
        let mut said = vec![format!("{} deleted", d.prop.name)];
        let mut written = 0;
        let others: Vec<String> = d.maps.iter().filter(|m| **m != self.map.id).cloned().collect();
        let content = self.content.clone();
        let model = d.prop.model.as_deref().filter(|_| model_too).map(|m| d.space.asset(m));
        #[cfg(not(target_arch = "wasm32"))]
        {
            let root = std::path::PathBuf::from(std::env::var("GAME_ROOT").unwrap_or_else(|_| ".".into()));
            let _ = std::fs::remove_file(root.join(d.space.dir()).join("data").join("props").join(format!("{id}.json")));
            if let Some(m) = &model {
                match std::fs::remove_file(root.join(m)) {
                    Ok(_) => said.push(format!("its model {m} gone")),
                    Err(e) => said.push(format!("its model {m} stays ({e})")),
                }
                self.files.forget(m);
            }
            for e in others.iter().filter_map(|i| content.maps.entry(i)) {
                match content::disk::save(&root, e.space, &e.value) {
                    Ok(_) => written += 1,
                    Err(e) => said.push(e),
                }
            }
            for e in d.templates.iter().filter_map(|i| content.templates.entry(i)) {
                match content::disk::save(&root, e.space, &e.value) {
                    Ok(_) => written += 1,
                    Err(e) => said.push(e),
                }
            }
            for e in d.terrains.iter().filter_map(|i| content.terrains.entry(i)) {
                match content::disk::save(&root, e.space, &e.value) {
                    Ok(_) => written += 1,
                    Err(e) => said.push(e),
                }
            }
            self.assets.seen = snapshot(&root);
        }
        #[cfg(target_arch = "wasm32")]
        {
            use super::saving::{browser_save_record, keeps};
            if keeps() {
                crate::keep::keep_removed(&format!("{}/data/props/{id}.json", d.space.dir()));
                if let Some(m) = &model {
                    crate::keep::keep_removed(m);
                    said.push(format!("its model {m} gone"));
                }
            }
            if let Some(m) = &model {
                self.files.forget(m);
            }
            for e in others.iter().filter_map(|i| content.maps.entry(i)) {
                match browser_save_record(e.space, &e.value, &format!("{}.json", e.value.id)) {
                    Ok(_) => written += 1,
                    Err(e) => said.push(e),
                }
            }
            for e in d.templates.iter().filter_map(|i| content.templates.entry(i)) {
                match browser_save_record(e.space, &e.value, &format!("{}.json", e.value.id)) {
                    Ok(_) => written += 1,
                    Err(e) => said.push(e),
                }
            }
            for e in d.terrains.iter().filter_map(|i| content.terrains.entry(i)) {
                match browser_save_record(e.space, &e.value, &format!("{}.json", e.value.id)) {
                    Ok(_) => written += 1,
                    Err(e) => said.push(e),
                }
            }
        }
        // what was written is saved now; the map when it named it
        self.note_saved_records("maps", &others);
        self.note_saved_records("templates", &d.templates);
        self.note_saved_records("terrains", &d.terrains);
        self.note_saved_removed("props", id);
        if map_changed {
            self.save_some(true);
        }
        if written > 0 {
            said.push(format!("{written} other record{} written", if written == 1 { "" } else { "s" }));
        }
        if !self.status.is_empty() {
            said.push(std::mem::take(&mut self.status));
        }
        self.status = said.join(" · ");
        platform::set_hook("deleted", id);
        true
    }

    pub(super) fn assets_panel(&mut self, ui: &mut egui::Ui) {
        let folders = self.asset_folders();
        let content = self.content.clone();
        let count = |f: &str| content.props.iter().filter(|p| in_folder(p, f)).count();
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            let filter = ui.add(egui::TextEdit::singleline(&mut self.assets.filter).hint_text("Filter: name, id, category").desired_width(180.0));
            mark("uiAssetFilter", &filter);
            // the game's own, the temporary placeholders, or both
            for (space, label, about) in [(None, "all", "Every asset"), (Some(Space::Content), "game", "The game's own: content/, committed"), (Some(Space::Temporary), "temporary", "Placeholders: temporary/, never committed")] {
                let r = ui.selectable_label(self.assets.space == space, label).on_hover_text(about);
                mark(&format!("uiAssetSpace_{label}"), &r);
                if r.clicked() {
                    self.assets.space = space;
                }
            }
            platform::set_hook("assetspace", match self.assets.space {
                None => "all",
                Some(Space::Content) => "game",
                Some(Space::Temporary) => "temporary",
            });
            // the items: not props, so no folder of theirs among the props' (nothing dragged or
            // dropped on it), in this line where it's always in sight
            ui.separator();
            let items = ui.selectable_label(self.assets.folder.as_deref() == Some(ITEMS), format!("{ITEMS} ({})", content.items.len())).on_hover_text("Every item: its category (the Bag's pocket), its cost, and whether creatures drop it or it's gathered in the world");
            mark("uiFolder_Items", &items);
            if items.clicked() {
                self.assets.folder = Some(ITEMS.into());
            }
            // the visual effects, as the items: records, not props
            let vfx = ui.selectable_label(self.assets.folder.as_deref() == Some(VFX), format!("Visual effects ({})", content.vfx.len() + content.emitters.len())).on_hover_text("Every particle system and shared emitter, to open in the Visual effects panel");
            mark("uiFolder_Vfx", &vfx);
            if vfx.clicked() {
                self.assets.folder = Some(VFX.into());
            }
            // what files hovering would do: in this line, so nothing moves under them
            if self.assets.hovering {
                let to = self.assets.folder.clone().unwrap_or_else(|| IMPORTED.into());
                ui.label(RichText::new(format!("Drop them on a folder (elsewhere: into {to})")).strong().color(Color32::from_rgb(255, 200, 90)));
            } else {
                ui.label(RichText::new("Drag rows onto folders · drop .glb files on a folder").color(Color32::GRAY));
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let n = self.assets.changed();
                let save = ui.add_enabled(n > 0, egui::Button::new(format!("Save {n} changed")));
                mark("uiSaveAssets", &save);
                if save.clicked() {
                    self.save_assets();
                }
                let all = ui.button("All props to Blender").on_hover_text("One .glb with every prop laid out by category, each with its cells and its light");
                mark("uiExportProps", &all);
                if all.clicked() {
                    self.export_props();
                }
                ui.checkbox(&mut self.assets.to_temporary, "Drops go to temporary/")
                    .on_hover_text("Placeholders, never committed. Off: the game's own content/ (only what you made or may share)");
            });
        });
        ui.separator();
        self.assets.rows.clear();
        let height = ui.available_height();
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.set_width(220.0);
                egui::ScrollArea::vertical().id_salt("asset-folders").max_height(height).show(ui, |ui| {
                    let all = ui.selectable_label(self.assets.folder.is_none(), format!("All assets ({})", content.props.len()));
                    mark("uiFolder_All", &all);
                    if all.clicked() {
                        self.assets.folder = None;
                    }
                    for f in &folders {
                        let depth = f.matches('/').count();
                        let name = f.rsplit('/').next().unwrap_or(f);
                        let n = if f == CREATURES { content.creatures.len() } else { count(f) };
                        let r = ui
                            .horizontal(|ui| {
                                ui.add_space(14.0 * depth as f32);
                                let r = ui.selectable_label(self.assets.folder.as_deref() == Some(f.as_str()), format!("{name} ({n})"));
                                if f == CREATURES {
                                    r.on_hover_text("Every creature: its model (under Models: a prop of the creature category, one made by a request of the creature variety or dropped here), whether it's drawn toon, what it drops")
                                } else {
                                    r
                                }
                            })
                            .inner;
                        mark(&format!("uiFolder_{}", f.replace(['/', ' '], "_")), &r);
                        if r.clicked() {
                            self.assets.folder = Some(f.clone());
                        }
                        // a row dragged here: the prop goes in this folder too
                        if r.dnd_hover_payload::<String>().is_some() || (self.assets.hovering && r.contains_pointer()) {
                            ui.painter().rect_stroke(r.rect.expand(2.0), 3.0, (1.5, Color32::from_rgb(255, 200, 90)), egui::StrokeKind::Outside);
                        }
                        if let Some(id) = r.dnd_release_payload::<String>() {
                            self.add_to_folder(&id, f);
                        }
                        self.assets.rows.push((f.clone(), r.rect));
                    }
                    ui.separator();
                    if let Some(c) = self.changes() {
                        let r = c.review();
                        let n = r.collections().get("props").map(|c| c.total()).unwrap_or(0) + if c.own() { 0 } else { r.assets().len() };
                        let (label, about) = if c.own() {
                            (format!("Changed, unsaved ({n})"), "The props you've changed, added or taken out since the last save")
                        } else {
                            (format!("Changed in the PR ({n})"), "The props and the assets the pull request under review adds, changes or takes out")
                        };
                        let changed = ui.selectable_label(self.assets.folder.as_deref() == Some(REVIEWED), label).on_hover_text(about);
                        mark("uiFolder_Changed", &changed);
                        if changed.clicked() {
                            self.assets.folder = Some(REVIEWED.into());
                        }
                    } else if self.assets.folder.as_deref() == Some(REVIEWED) {
                        self.assets.folder = None;
                    }
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        ui.add(egui::TextEdit::singleline(&mut self.assets.new_folder).hint_text("New folder (a/b)").desired_width(130.0));
                        if ui.button("Add").clicked() {
                            let name: String = self.assets.new_folder.split('/').map(str::trim).filter(|s| !s.is_empty()).collect::<Vec<_>>().join("/");
                            if !name.is_empty() {
                                self.assets.made.insert(name.clone());
                                self.assets.folder = Some(name);
                                self.assets.new_folder.clear();
                            }
                        }
                    });
                });
            });
            ui.separator();
            ui.vertical(|ui| {
                egui::ScrollArea::both().id_salt("asset-list").max_height(height).show(ui, |ui| self.asset_table(ui));
            });
        });
        // what's being dragged, by the pointer
        let ctx = ui.ctx().clone();
        if let (Some(id), Some(pos)) = (egui::DragAndDrop::payload::<String>(&ctx), ctx.pointer_latest_pos()) {
            egui::Area::new(egui::Id::new("asset-drag")).order(egui::Order::Tooltip).fixed_pos(pos + egui::vec2(14.0, 10.0)).interactable(false).show(&ctx, |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| ui.label(format!("{id}: onto a folder")));
            });
        }
        crate::platform::set_hook("assets", &content.props.len().to_string());
        crate::platform::set_hook("toonprops", &content.props.iter().filter(|p| p.toon).map(|p| p.id.as_str()).collect::<Vec<_>>().join(","));
        crate::platform::set_hook("assetsdirty", &self.assets.dirty.len().to_string());
        crate::platform::set_hook("creaturesdirty", &self.assets.creatures_dirty.len().to_string());
        crate::platform::set_hook("itemsdirty", &self.assets.items_dirty.len().to_string());
        crate::platform::set_hook("folder", self.assets.folder.as_deref().unwrap_or(""));
    }

    fn asset_table(&mut self, ui: &mut egui::Ui) {
        if self.assets.folder.as_deref() == Some(CREATURES) {
            self.creature_table(ui);
            return;
        }
        if self.assets.folder.as_deref() == Some(ITEMS) {
            self.item_table(ui);
            return;
        }
        if self.assets.folder.as_deref() == Some(VFX) {
            self.vfx_table(ui);
            return;
        }
        let content = self.content.clone();
        let filter = self.assets.filter.to_lowercase();
        let folder = self.assets.folder.clone();
        let reviewed = folder.as_deref() == Some(REVIEWED);
        let rows: Vec<_> = content
            .props
            .entries()
            .iter()
            .filter(|e| if reviewed { self.review_kind("props", &e.value.id).is_some() } else { folder.as_deref().map(|f| in_folder(&e.value, f)).unwrap_or(true) })
            .filter(|e| self.assets.space.is_none_or(|s| e.space == s))
            .filter(|e| filter.is_empty() || e.value.id.contains(&filter) || e.value.name.to_lowercase().contains(&filter) || e.value.category.contains(&filter))
            .collect();
        crate::platform::set_hook("shown", &rows.iter().map(|e| e.value.id.as_str()).collect::<Vec<_>>().join(","));
        // what the pull request takes out: no longer here, listed by name
        let removed: Vec<(String, String)> = self.changes().map(|c| c.review().records_of("props").into_iter().filter(|(_, k)| *k == content::diff::Kind::Removed).map(|(id, _)| (c.review().name_of("props", &id), id)).collect()).unwrap_or_default();
        let assets: Vec<(String, String, content::diff::Kind)> = if reviewed { self.reviewing().map(|r| r.assets()).unwrap_or_default() } else { vec![] };
        if rows.is_empty() && !reviewed {
            hint(ui, if folder.as_deref() == Some(CREATURE_MODELS) {
                "No creature models yet: a request of the creature variety adds one, or drop a .glb here (a creature record is made for it)."
            } else if self.assets.space.is_some() {
                "Nothing of this space here."
            } else {
                "Nothing here yet: drag rows from another folder, or drop .glb files on this one."
            });
            return;
        }
        if reviewed {
            for (name, id) in &removed {
                ui.horizontal(|ui| {
                    review::change_badge(ui, content::diff::Kind::Removed);
                    ui.label(RichText::new(name).strong());
                    ui.label(RichText::new(id).monospace().size(11.0).color(Color32::GRAY));
                });
            }
            for (kind, name, k) in &assets {
                ui.horizontal(|ui| {
                    review::change_badge(ui, *k);
                    ui.label(RichText::new(format!("{kind}/{name}")).monospace().size(12.0));
                });
            }
            if rows.is_empty() {
                if removed.is_empty() && assets.is_empty() {
                    hint(ui, "The pull request changes no prop and no asset.");
                }
                return;
            }
        }
        let mut picked = None;
        let mut light_edit = None;
        let mut rename: Option<Renaming> = None;
        let mut delete: Option<Deleting> = None;
        let mut changes: Vec<(String, Change)> = vec![];
        let mut out_of: Option<(String, String)> = None;
        let (mut search, mut open) = (std::mem::take(&mut self.assets.category_search), self.assets.category_open);
        let made = self.requests.made_props(&content);
        egui::Grid::new("asset-grid").striped(true).num_columns(8).spacing([14.0, 5.0]).show(ui, |ui| {
            for h in ["Name", "Id", "", "Does", "Category", "Size", "Model", "Folders"] {
                ui.label(RichText::new(h).strong().size(11.5));
            }
            ui.end_row();
            for e in rows {
                let p = &e.value;
                let chosen = self.prop.as_deref() == Some(p.id.as_str());
                let dirty = if self.assets.dirty.contains(&p.id) { " •" } else { "" };
                let r = ui.selectable_label(chosen, format!("{}{dirty}", p.name)).interact(Sense::drag()).on_hover_text("Click: use it. Drag: onto a folder");
                r.dnd_set_drag_payload(p.id.clone());
                mark(&format!("uiAsset_{}", p.id), &r);
                if r.clicked() {
                    picked = Some(p.id.clone());
                }
                ui.horizontal(|ui| {
                    ui.label(RichText::new(&p.id).monospace().size(11.0).color(Color32::GRAY));
                    if super::row_icon(ui, egui::include_image!("../../icons/edit.svg"), false, "Rename it: its name, its id (wherever it's named follows)", &format!("uiRename_{}", p.id)).clicked() {
                        rename = Some(Renaming::of(p));
                    }
                    if super::row_icon(ui, egui::include_image!("../../icons/trash.svg"), false, "Delete it, and every use of it in the project", &format!("uiDelete_{}", p.id)).clicked() {
                        delete = Some(Deleting::of(p, &content));
                    }
                });
                ui.horizontal(|ui| {
                    badge(ui, e.space);
                    if let Some(k) = self.review_kind("props", &p.id) {
                        let b = review::change_badge(ui, k).on_hover_text(self.review_changes("props", &p.id, "").map(|(_, about)| about).unwrap_or_default());
                        mark(&format!("uiChanged_props_{}", p.id), &b);
                    }
                });
                ui.horizontal(|ui| {
                    // toggles: lit when on
                    let blocks = !p.blocks;
                    if ui.selectable_label(p.blocks, "blocks").on_hover_text("The player can't walk through it").clicked() {
                        changes.push((p.id.clone(), Box::new(move |q: &mut Prop| q.blocks = blocks)));
                    }
                    let solid = !p.unstackable;
                    let r = ui.selectable_label(p.unstackable, "unstackable").on_hover_text("Nothing goes on it or overlaps it, and it goes on nothing");
                    mark(&format!("uiUnstackable_{}", p.id), &r);
                    if r.clicked() {
                        changes.push((p.id.clone(), Box::new(move |q: &mut Prop| q.unstackable = solid)));
                    }
                    if p.on_walls() {
                        ui.label(RichText::new("on walls").color(Color32::GRAY));
                    }
                    let lit = ui.selectable_label(p.light.is_some(), "light").on_hover_text(if p.light.is_some() { "The light it gives off: click to change it" } else { "Give it a light (a lamp)" });
                    mark(&format!("uiLight_{}", p.id), &lit);
                    if lit.clicked() {
                        light_edit = Some(p.id.clone());
                    }
                    // (a request's model: toon, never switched off)
                    let toon = !p.toon;
                    let locked = p.toon && made.contains(&p.id);
                    let r = ui.add_enabled(!locked, egui::Button::selectable(p.toon, "toon")).on_hover_text("Drawn with the toon look: light in steps, ink lines (Post-processing sets how)").on_disabled_hover_text(MADE_TOON);
                    mark(&format!("uiToon_{}", p.id), &r);
                    if r.clicked() {
                        changes.push((p.id.clone(), Box::new(move |q: &mut Prop| q.toon = toon)));
                    }
                    if is_character(&p.category) {
                        let free = !p.free_move;
                        let r = ui.selectable_label(p.free_move, "free movement").on_hover_text("Moves freely, not cell by cell: the arrows combined, sliding along what blocks (the player's stand-in, when it's this)");
                        mark(&format!("uiFree_{}", p.id), &r);
                        if r.clicked() {
                            changes.push((p.id.clone(), Box::new(move |q: &mut Prop| q.free_move = free)));
                        }
                    }
                });
                let mut category = p.category.clone();
                if category_picker(ui, ("asset-category", p.id.as_str()), &mut category, &mut search, &mut open, &format!("uiCategoryPick_{}", p.id)) {
                    changes.push((p.id.clone(), Box::new(move |q: &mut Prop| recategorized(q, category))));
                }
                ui.label(format!("{}×{} · {:.2}", p.footprint[0], p.footprint[1], p.height)).on_hover_text("Footprint in cells, height");
                match &p.model {
                    Some(m) => {
                        let state = if self.models.contains_key(&p.id) {
                            ""
                        } else if self.model_failed.contains(&p.id) {
                            " (won't load)"
                        } else {
                            " (loading)"
                        };
                        ui.label(format!("{}{state}", m.rsplit('/').next().unwrap_or(m)));
                    }
                    None => {
                        ui.label(RichText::new(format!("stand-in, {} part{}", p.parts.len(), if p.parts.len() == 1 { "" } else { "s" })).color(Color32::GRAY));
                    }
                }
                ui.horizontal(|ui| {
                    let own = !p.folders.is_empty();
                    let folders = p.folders();
                    for f in &folders {
                        let chip = egui::Button::new(RichText::new(if folders.len() > 1 { format!("{f} ×") } else { f.clone() }).size(11.0)).small();
                        let r = ui.add_enabled(folders.len() > 1, chip).on_hover_text(if own { "Take it out of this folder" } else { "Its category's folder" });
                        if r.clicked() {
                            out_of = Some((p.id.clone(), f.clone()));
                        }
                    }
                });
                ui.end_row();
            }
        });
        (self.assets.category_search, self.assets.category_open) = (search, open);
        for (id, change) in changes {
            self.change_prop(&id, change);
        }
        self.ensure_creatures();
        if let Some(r) = rename {
            self.assets.renaming = Some(r);
        }
        if let Some(d) = delete {
            self.assets.deleting = Some(d);
        }
        if let Some((id, f)) = out_of {
            self.take_from_folder(&id, &f);
        }
        if let Some(id) = picked {
            self.use_prop(&id);
        }
        if light_edit.is_some() {
            self.assets.light_edit = light_edit;
        }
    }

    /// The creatures, under the folders' Creatures: whether each is toon.
    fn creature_table(&mut self, ui: &mut egui::Ui) {
        let content = self.content.clone();
        let filter = self.assets.filter.to_lowercase();
        let rows: Vec<_> = content
            .creatures
            .entries()
            .iter()
            .filter(|e| self.assets.space.is_none_or(|s| e.space == s))
            .filter(|e| filter.is_empty() || e.value.id.contains(&filter) || e.value.name.to_lowercase().contains(&filter))
            .collect();
        crate::platform::set_hook("shown", &rows.iter().map(|e| e.value.id.as_str()).collect::<Vec<_>>().join(","));
        if rows.is_empty() {
            hint(ui, if self.assets.space.is_some() { "No creatures of this space." } else { "No creatures yet: a request of the creature variety makes one (its model under Models), or drop a .glb here." });
            return;
        }
        hint(ui, "Their models are under Models: a prop of the creature category stands for its creature on the map (a creature without one is drawn as its pictures).");
        let mut changes: Vec<(String, bool)> = vec![];
        let mut drops_edit = None;
        let checked = self.drop_checked();
        let made = self.requests.made_props(&content);
        egui::Grid::new("creature-grid").striped(true).num_columns(7).spacing([14.0, 5.0]).show(ui, |ui| {
            for h in ["Name", "Id", "", "Model", "Types", "Does", "Drops"] {
                ui.label(RichText::new(h).strong().size(11.5));
            }
            ui.end_row();
            for e in rows {
                let c = &e.value;
                let dirty = if self.assets.creatures_dirty.contains(&c.id) { " •" } else { "" };
                ui.label(format!("{}{dirty}", c.name));
                ui.label(RichText::new(&c.id).monospace().size(11.0).color(Color32::GRAY));
                badge(ui, e.space);
                match c.prop.as_ref().and_then(|p| content.props.get(p)) {
                    Some(p) => ui.label(p.name.clone()).on_hover_text(format!("The prop standing for it on the map: {} (under Creatures/Models)", p.id)),
                    None => ui.label(RichText::new(if c.prop.is_some() { "a missing prop" } else { "its pictures" }).color(Color32::GRAY)),
                };
                ui.label(c.types.join(", "));
                ui.horizontal(|ui| {
                    // (its model a request's: toon, never switched off)
                    let locked = c.toon && c.prop.as_ref().is_some_and(|p| made.contains(p));
                    let r = ui.add_enabled(!locked, egui::Button::selectable(c.toon, "toon")).on_hover_text("Drawn with the toon look: ink lines round its picture (Post-processing sets how)").on_disabled_hover_text(MADE_TOON);
                    mark(&format!("uiToon_{}", c.id), &r);
                    if r.clicked() {
                        changes.push((c.id.clone(), !c.toon));
                    }
                    if c.light.is_some() {
                        ui.label(RichText::new("light").color(Color32::GRAY));
                    }
                    if c.sound.is_some() {
                        ui.label(RichText::new("sound").color(Color32::GRAY));
                    }
                });
                ui.horizontal(|ui| {
                    let what = if c.drops.is_empty() {
                        "none".to_string()
                    } else {
                        c.drops.iter().map(|d| format!("{} {}%", content.items.get(&d.item).map_or(d.item.as_str(), |i| i.name.as_str()), d.rate)).collect::<Vec<_>>().join(", ")
                    };
                    let r = ui.selectable_label(self.assets.drops_edit.as_deref() == Some(c.id.as_str()), what).on_hover_text("What it leaves when it's beaten: click to change it");
                    mark(&format!("uiDrops_{}", c.id), &r);
                    if r.clicked() {
                        drops_edit = Some(c.id.clone());
                    }
                    let at = format!("creatures/{}: drops", c.id);
                    if checked.iter().any(|p| p.starts_with(&at)) {
                        ui.label(RichText::new("⚠").color(Color32::from_rgb(255, 110, 100))).on_hover_text("The content check finds a problem in its drops: click them to see it");
                    }
                    if let Some((kind, about)) = self.review_changes("creatures", &c.id, "drops") {
                        review::dot(ui, kind, &about);
                    }
                });
                ui.end_row();
            }
        });
        for (id, toon) in changes {
            self.change_creature(&id, |c| c.toon = toon);
        }
        if drops_edit.is_some() {
            self.assets.drops_edit = drops_edit;
        }
    }

    /// The items, under the folders' Items: each one's category (the Bag's pocket), its cost,
    /// where it comes from (dropped by creatures, gathered in the world, or neither: never
    /// both) and the creatures that drop it; under them, the content check's words on them.
    fn item_table(&mut self, ui: &mut egui::Ui) {
        let content = self.content.clone();
        let filter = self.assets.filter.to_lowercase();
        let rows: Vec<_> = content
            .items
            .entries()
            .iter()
            .filter(|e| self.assets.space.is_none_or(|s| e.space == s))
            .filter(|e| filter.is_empty() || e.value.id.contains(&filter) || e.value.name.to_lowercase().contains(&filter) || e.value.pocket.contains(&filter))
            .collect();
        crate::platform::set_hook("shown", &rows.iter().map(|e| e.value.id.as_str()).collect::<Vec<_>>().join(","));
        if rows.is_empty() {
            hint(ui, if self.assets.space.is_some() { "No items of this space." } else { "No items yet." });
            return;
        }
        hint(ui, "An item is dropped by creatures (their drops, under Creatures) or gathered in the world, never both. Its category is the Bag's pocket it goes in.");
        let pockets: Vec<(String, String)> = content.world().bag.pockets.iter().map(|p| (p.id.clone(), p.name.clone())).collect();
        let mut changes: Vec<(String, ItemChange)> = vec![];
        egui::Grid::new("item-grid").striped(true).num_columns(7).spacing([14.0, 5.0]).show(ui, |ui| {
            for h in ["Name", "Id", "", "Category", "Cost", "Comes from", "Dropped by"] {
                ui.label(RichText::new(h).strong().size(11.5));
            }
            ui.end_row();
            for e in rows {
                let i = &e.value;
                let dirty = if self.assets.items_dirty.contains(&i.id) { " •" } else { "" };
                ui.label(format!("{}{dirty}", i.name)).on_hover_text(&i.description);
                ui.label(RichText::new(&i.id).monospace().size(11.0).color(Color32::GRAY));
                ui.horizontal(|ui| {
                    badge(ui, e.space);
                    if let Some(k) = self.review_kind("items", &i.id) {
                        let b = review::change_badge(ui, k).on_hover_text(self.review_changes("items", &i.id, "").map(|(_, about)| about).unwrap_or_default());
                        mark(&format!("uiChanged_items_{}", i.id), &b);
                    }
                });
                // (a pocket the Bag hasn't stays listed, so it shows as it is)
                let mut pocket = i.pocket.clone();
                let shown = pockets.iter().find(|(id, _)| *id == pocket).map_or(pocket.clone(), |(_, name)| name.clone());
                let r = egui::ComboBox::from_id_salt(("item-pocket", i.id.as_str())).selected_text(shown).width(110.0).show_ui(ui, |ui| {
                    for (id, name) in &pockets {
                        let r = ui.selectable_value(&mut pocket, id.clone(), name);
                        mark(&format!("uiPocket_{}_{id}", i.id), &r);
                    }
                    if !pockets.iter().any(|(id, _)| *id == i.pocket) {
                        ui.selectable_value(&mut pocket, i.pocket.clone(), format!("{} (no such pocket)", i.pocket));
                    }
                });
                mark(&format!("uiPocketPick_{}", i.id), &r.response);
                if pocket != i.pocket {
                    changes.push((i.id.clone(), Box::new(move |q: &mut content::Item| q.pocket = pocket)));
                }
                let mut price = i.price;
                let r = ui.add(egui::DragValue::new(&mut price).range(0..=999_999)).on_hover_text("What it costs");
                mark(&format!("uiCost_{}", i.id), &r);
                if price != i.price {
                    changes.push((i.id.clone(), Box::new(move |q: &mut content::Item| q.price = price)));
                }
                ui.horizontal(|ui| {
                    for (source, word, about) in [("drop", "dropped", "Creatures drop it (their drops name it)"), ("gather", "gathered", "Found in the world: never in a creature's drops"), ("", "neither", "Neither dropped nor gathered")] {
                        let r = ui.selectable_label(i.source == source, word).on_hover_text(about);
                        mark(&format!("uiSource_{}_{word}", i.id), &r);
                        if r.clicked() && i.source != source {
                            changes.push((i.id.clone(), Box::new(move |q: &mut content::Item| q.source = source.to_string())));
                        }
                    }
                    if !i.source.is_empty() && !content::ITEM_SOURCES.contains(&i.source.as_str()) {
                        ui.label(RichText::new(format!("\"{}\"", i.source)).color(Color32::from_rgb(255, 110, 100)));
                    }
                });
                let by: Vec<&str> = content.creatures.iter().filter(|c| c.drops.iter().any(|d| d.item == i.id)).map(|c| c.name.as_str()).collect();
                ui.label(if by.is_empty() { RichText::new("nothing").color(Color32::GRAY) } else { RichText::new(by.join(", ")) });
                ui.end_row();
            }
        });
        for (id, change) in changes {
            self.change_item(&id, change);
        }
        let checked = self.drop_checked();
        crate::platform::set_hook("dropproblems", &checked.len().to_string());
        if !checked.is_empty() {
            section(ui, "The content check");
            for p in checked.iter() {
                problem(ui, p);
            }
        }
    }

    /// A prop's record, in the inspector of a placed prop: what it is, what it does, its
    /// light and its sound, and the way to Blender. Changes wait in the asset browser's
    /// "Save changed" (Ctrl+S saves them with the map).
    pub(super) fn prop_settings(&mut self, ui: &mut egui::Ui, id: &str) {
        let Some(e) = self.content.props.entry(id).cloned() else { return };
        let p = e.value;
        let mut after = p.clone();
        let made = self.requests.made_props(&self.content);
        section(ui, "Prop");
        ui.horizontal(|ui| {
            badge(ui, e.space);
            if let Some(k) = self.review_kind("props", id) {
                review::change_badge(ui, k).on_hover_text(self.review_changes("props", id, "").map(|(_, about)| about).unwrap_or_default());
            }
            ui.label(RichText::new(&p.id).monospace().size(11.0).color(Color32::GRAY));
            if super::row_icon(ui, egui::include_image!("../../icons/edit.svg"), false, "Rename it: its name, its id (wherever it's named follows)", "uiRenameProp").clicked() {
                self.assets.renaming = Some(Renaming::of(&p));
            }
            if super::row_icon(ui, egui::include_image!("../../icons/trash.svg"), false, "Delete it, and every use of it in the project", "uiDeleteProp").clicked() {
                self.assets.deleting = Some(Deleting::of(&p, &self.content));
            }
            if self.assets.dirty.contains(id) {
                let save = ui.small_button("Save prop").on_hover_text("Writes its record (Ctrl+S does too)");
                mark("uiSaveProp", &save);
                if save.clicked() {
                    self.save_assets();
                }
            }
        });
        ui.horizontal(|ui| {
            ui.label("Name");
            ui.add(egui::TextEdit::singleline(&mut after.name).desired_width(150.0));
            self.change_mark(ui, "props", id, "name");
        });
        ui.horizontal(|ui| {
            ui.label("Category");
            self.change_mark(ui, "props", id, "category");
            let mut category = after.category.clone();
            let (mut search, mut open) = (std::mem::take(&mut self.assets.category_search), self.assets.category_open);
            if category_picker(ui, ("prop-category", id), &mut category, &mut search, &mut open, "uiPropCategory") {
                recategorized(&mut after, category);
            }
            (self.assets.category_search, self.assets.category_open) = (search, open);
        });
        ui.horizontal(|ui| {
            ui.label("Cells");
            self.change_mark(ui, "props", id, "footprint");
            self.change_mark(ui, "props", id, "height");
            ui.add(egui::DragValue::new(&mut after.footprint[0]).range(1..=32)).on_hover_text("Along x");
            ui.add(egui::DragValue::new(&mut after.footprint[1]).range(1..=32)).on_hover_text("Along z");
            ui.label("high");
            ui.add(egui::DragValue::new(&mut after.height).speed(0.05).range(0.05..=40.0));
        });
        if matches!(after.category.as_str(), "window") {
            ui.horizontal(|ui| {
                ui.label("Sill");
                ui.add(egui::DragValue::new(&mut after.sill).speed(0.05).range(0.0..=4.0)).on_hover_text("How high above the floor a window starts");
            });
        }
        if after.category == "container" {
            ui.horizontal(|ui| {
                ui.label("Emptied");
                let props: Vec<(String, String)> = self.content.props.iter().filter(|q| q.id != id).map(|q| (q.id.clone(), q.name.clone())).collect();
                let shown = after.emptied.as_ref().and_then(|e| props.iter().find(|(i, _)| i == e)).map(|(_, n)| n.clone()).unwrap_or_else(|| "as it is".into());
                let r = egui::ComboBox::from_id_salt(("prop-emptied", id)).selected_text(shown).width(150.0).show_ui(ui, |ui| {
                    if ui.selectable_label(after.emptied.is_none(), "as it is").on_hover_text("Taken, it stays as it is").clicked() {
                        after.emptied = None;
                    }
                    for (pid, name) in &props {
                        if ui.selectable_label(after.emptied.as_deref() == Some(pid.as_str()), name).on_hover_text(pid).clicked() {
                            after.emptied = Some(pid.clone());
                        }
                    }
                });
                mark("uiPropEmptied", &r.response);
            });
            hint(ui, "The prop drawn in its place once its item was taken: an open chest, the rubble scattered.");
        }
        ui.horizontal(|ui| {
            let blocks = ui.selectable_label(after.blocks, "blocks").on_hover_text("The player can't walk through it");
            mark("uiPropBlocks", &blocks);
            if blocks.clicked() {
                after.blocks = !after.blocks;
            }
            let solid = ui.selectable_label(after.unstackable, "unstackable").on_hover_text("Nothing goes on it or overlaps it, and it goes on nothing");
            if solid.clicked() {
                after.unstackable = !after.unstackable;
            }
            // (a request's model: toon, never switched off)
            let toon = ui.add_enabled(!(after.toon && made.contains(id)), egui::Button::selectable(after.toon, "toon")).on_hover_text("Drawn with the toon look: light in steps, ink lines (Post-processing sets how)").on_disabled_hover_text(MADE_TOON);
            mark("uiPropToon", &toon);
            if toon.clicked() {
                after.toon = !after.toon;
            }
            if is_character(&after.category) {
                let free = ui.selectable_label(after.free_move, "free movement").on_hover_text("Moves freely, not cell by cell: the arrows combined, sliding along what blocks (the player's stand-in, when it's this)");
                mark("uiPropFree", &free);
                if free.clicked() {
                    after.free_move = !after.free_move;
                }
            }
        });
        // in the wind: a model by its paint, a stand-in by its record
        match self.models.get(id) {
            Some(m) if m.wind > 0 => hint(ui, &format!("Moves in the wind by its model's paint ({} vertices).", m.wind)),
            Some(_) => hint(ui, "Still in the wind: its model isn't painted for it (in Blender, a \"wind\" colour layer: R sway, G flutter, B phase)."),
            None => {
                // (their sliders no wider than what's left beside "Wind" leaves their value
                // and name room for, as narrow as the inspector is)
                let narrower = |ui: &mut egui::Ui| ui.spacing_mut().slider_width = ui.spacing().slider_width.min(ui.available_width() - 110.0).max(40.0);
                ui.horizontal(|ui| {
                    ui.label("Wind").on_hover_text("How its stand-in moves in the wind (a model is painted for it instead)");
                    narrower(ui);
                    let r = ui.add(egui::Slider::new(&mut after.wind.sway, 0.0..=1.0).text("sway")).on_hover_text("Bending with the wind, more the higher up (0: not at all)");
                    mark("uiPropSway", &r);
                });
                ui.horizontal(|ui| {
                    ui.add_space(34.0);
                    narrower(ui);
                    let r = ui.add(egui::Slider::new(&mut after.wind.flutter, 0.0..=1.0).text("flutter")).on_hover_text("A leaves' quick shiver");
                    mark("uiPropFlutter", &r);
                });
            }
        }
        // a railing's piece: its style, a span or a post, what its ends say or what it takes
        // and where it stands, how likely it's picked (`world::railings` puts them together)
        if after.category == "railing" {
            let r = after.railing.get_or_insert_with(|| content::RailingPiece { style: content::DEFAULT_RAILING.into(), ..Default::default() });
            section(ui, "Railing piece");
            ui.horizontal(|ui| {
                ui.label("Style");
                ui.add(egui::TextEdit::singleline(&mut r.style).desired_width(110.0)).on_hover_text("The pieces of one style are put together into a railing");
            });
            ui.horizontal(|ui| {
                ui.radio_value(&mut r.part, "span".to_string(), "Span").on_hover_text("Along one cell edge: modelled from x -0.5 to 0.5, z across");
                ui.radio_value(&mut r.part, "post".to_string(), "Post").on_hover_text("On a point where spans meet or end: at the origin, +x along a span");
            });
            let words = |ui: &mut egui::Ui, list: &mut Vec<String>, about: &str| {
                let mut text = list.join(", ");
                if ui.add(egui::TextEdit::singleline(&mut text).desired_width(140.0)).on_hover_text(about).changed() {
                    *list = text.split(',').map(|w| w.trim().to_string()).filter(|w| !w.is_empty()).collect();
                }
            };
            if r.part == "span" {
                if r.ends.len() != 2 {
                    r.ends = vec!["rail".into(), "rail".into()];
                }
                ui.horizontal(|ui| {
                    ui.label("Ends");
                    ui.add(egui::TextEdit::singleline(&mut r.ends[0]).desired_width(60.0)).on_hover_text("What its -x end needs of the point there (a word a post takes: \"rail\", \"post\"...)");
                    ui.add(egui::TextEdit::singleline(&mut r.ends[1]).desired_width(60.0)).on_hover_text("What its +x end needs");
                });
            } else {
                ui.horizontal(|ui| {
                    ui.label("Takes");
                    words(ui, &mut r.takes, "The span ends it stands between, comma-separated");
                });
                ui.horizontal_wrapped(|ui| {
                    ui.label("Stands at");
                    for j in content::JUNCTIONS {
                        let mut on = r.at.iter().any(|a| a == j);
                        if ui.checkbox(&mut on, j).changed() {
                            r.at.retain(|a| a != j);
                            if on {
                                r.at.push(j.to_string());
                            }
                        }
                    }
                });
            }
            ui.horizontal(|ui| {
                ui.label("Weight");
                ui.add(egui::DragValue::new(&mut r.weight).speed(0.1).range(0.1..=100.0)).on_hover_text("How likely it's picked among the pieces that fit");
            });
        }
        // along ramps: stretched or copies side by side, how high it was made, its ends kept
        if let Some(f) = after.ramp.as_mut() {
            section(ui, "Along a ramp");
            hint(ui, "Made one cell deep, rising along -z from its foot (z 0.5, on the ground) to its top (z -0.5); laid on a ramp from its foot to its top and end to end, turned up its way.");
            ui.horizontal(|ui| {
                let r = ui.radio_value(&mut f.along, "stretch".to_string(), "Stretched").on_hover_text("One of it, stretched along the ramp");
                mark("uiRampStretch", &r);
                let r = ui.radio_value(&mut f.along, "repeat".to_string(), "Side by side").on_hover_text("Copies of it side by side, one per its width (stretched a little where the ramp's length isn't a whole number of them)");
                mark("uiRampRepeat", &r);
            });
            ui.horizontal(|ui| {
                ui.label("Rises");
                ui.add(egui::DragValue::new(&mut f.rise).speed(0.05).range(0.1..=40.0).suffix(" cells")).on_hover_text("How high its model rises from its foot to its top: a level when it was made (it's made a level of the world's)");
            });
            let width = after.footprint[0].max(1) as f64;
            ui.horizontal(|ui| {
                ui.label("Ends kept");
                ui.add(egui::DragValue::new(&mut f.ends).speed(0.01).range(0.0..=(width / 2.0 - 0.01)).suffix(" cells")).on_hover_text("How much of each of its ends (along x) keeps its size when it's stretched: a parapet, a post");
            });
        }
        // its light: the window
        ui.horizontal(|ui| {
            let light = ui.button(if p.light.is_some() { "Light…" } else { "Give it a light…" });
            mark("uiPropLight", &light);
            if light.clicked() {
                self.assets.light_edit = Some(id.to_string());
            }
            if let Some(l) = &p.light {
                swatch(ui, &l.color);
                hint(ui, &format!("{} ×{:.1}, {:.0} cells{}", l.kind, l.intensity, l.range, if l.night { ", at night" } else { "" }));
            }
        });
        // its sound: where its prop stands, looping
        match &mut after.sound {
            Some(s) => {
                ui.horizontal(|ui| {
                    ui.label("Sound");
                    ui.add(egui::TextEdit::singleline(&mut s.file).desired_width(140.0)).on_hover_text("A file under assets/ (sounds/hum.wav)");
                });
                // (the range's value is wider: "24.0 cells")
                ui.scope(|ui| {
                    ui.spacing_mut().slider_width = ui.spacing().slider_width.min(ui.available_width() - 130.0).max(40.0);
                    ui.add(egui::Slider::new(&mut s.volume, 0.0..=2.0).text("volume"));
                    ui.add(egui::Slider::new(&mut s.range, 1.0..=24.0).text("range").suffix(" cells"));
                });
                if ui.small_button("No sound").clicked() {
                    after.sound = None;
                }
            }
            None => {
                let give = ui.button("Give it a sound…").on_hover_text("A loop heard where it stands");
                mark("uiPropSound", &give);
                if give.clicked() {
                    after.sound = Some(content::Sound { file: "sounds/hum.wav".into(), ..Default::default() });
                }
            }
        }
        // the asset browser's folders it's in, and moving it to another
        let folders = after.folders();
        ui.horizontal_wrapped(|ui| {
            ui.label("In");
            for f in &folders {
                ui.label(RichText::new(f).size(11.0).color(Color32::from_gray(190)));
            }
        });
        let mut move_to = None;
        let all = self.asset_folders();
        let combo = egui::ComboBox::from_id_salt(("prop-move", id)).selected_text("Move to a folder…").width(170.0).show_ui(ui, |ui| {
            for f in &all {
                let r = ui.selectable_label(folders.contains(f), f);
                mark(&format!("uiMoveTo_{}", f.replace(['/', ' '], "_")), &r);
                if r.clicked() {
                    move_to = Some(f.clone());
                }
            }
        });
        mark("uiPropMoveTo", &combo.response);
        if let Some(f) = move_to {
            after.folders = vec![f];
        }
        // its model, and Blender
        ui.horizontal(|ui| {
            match &p.model {
                Some(m) => hint(ui, &format!("Model {m}")),
                None => hint(ui, &format!("A stand-in of {} shape{}", p.parts.len(), if p.parts.len() == 1 { "" } else { "s" })),
            }
        });
        ui.horizontal(|ui| {
            let edit = ui.button("Edit in Blender").on_hover_text(if cfg!(target_arch = "wasm32") {
                "Downloads it as a .glb for Blender; the add-on's Add to the project writes it back"
            } else {
                "Opens Blender on it (BLENDER names the program, else the PATH or Program Files); Add to the project with Replace sends it back, and it shows here within a second"
            });
            mark("uiEditBlender", &edit);
            if edit.clicked() {
                self.edit_in_blender(id);
            }
            let export = ui.small_button("To Blender").on_hover_text("A .glb of it, standing at the origin");
            if export.clicked() {
                self.export_prop(id);
            }
        });
        if after != p {
            self.change_prop(id, move |q| *q = after);
            self.need_props = true;
        }
        // a grass prop: the tall ground it grows through, the meadows it grows in
        if self.content.props.get(id).is_some_and(|q| q.category == "grass") {
            self.grows_in(ui, id);
            self.in_meadows(ui, id);
        }
    }

    /// The window where a prop's light is set.
    pub(super) fn light_window(&mut self, ui: &mut egui::Ui) {
        crate::platform::set_hook("lightedit", self.assets.light_edit.as_deref().unwrap_or(""));
        let Some(id) = self.assets.light_edit.clone() else { return };
        let Some(p) = self.content.props.get(&id).cloned() else {
            self.assets.light_edit = None;
            return;
        };
        let mut light = p.light.clone().unwrap_or_default();
        let (mut changed, mut remove, mut open) = (false, false, true);
        egui::Window::new(format!("Light of {}", p.name)).id(egui::Id::new("light-edit")).open(&mut open).collapsible(false).resizable(false).show(ui.ctx(), |ui| {
            hint(ui, "A spot is a cone of light from where it sits, the way it points; a point lights all around it. Neither casts a shadow.");
            egui::Grid::new("light-grid").num_columns(2).spacing([8.0, 4.0]).show(ui, |ui| {
                ui.label("Kind");
                ui.horizontal(|ui| {
                    for kind in ["spot", "point"] {
                        if ui.selectable_label(light.kind == kind, kind).clicked() && light.kind != kind {
                            light.kind = kind.into();
                            changed = true;
                        }
                    }
                });
                ui.end_row();
                ui.label("Colour");
                let mut rgb = hex_rgb(&light.color);
                if ui.color_edit_button_srgb(&mut rgb).changed() {
                    light.color = format!("#{:02x}{:02x}{:02x}", rgb[0], rgb[1], rgb[2]);
                    changed = true;
                }
                ui.end_row();
                ui.label("Intensity");
                changed |= ui.add(egui::Slider::new(&mut light.intensity, 0.0..=4.0)).changed();
                ui.end_row();
                ui.label("Range");
                changed |= ui.add(egui::Slider::new(&mut light.range, 1.0..=24.0).suffix(" cells")).changed();
                ui.end_row();
                if light.kind == "spot" {
                    ui.label("Cone");
                    changed |= ui.add(egui::Slider::new(&mut light.cone, 10.0..=170.0).suffix("°")).changed();
                    ui.end_row();
                }
                ui.label("Sits at");
                ui.horizontal(|ui| {
                    for v in light.at.iter_mut() {
                        changed |= ui.add(egui::DragValue::new(v).speed(0.05)).changed();
                    }
                });
                ui.end_row();
                if light.kind == "spot" {
                    ui.label("Points");
                    ui.horizontal(|ui| {
                        for v in light.aim.iter_mut() {
                            changed |= ui.add(egui::DragValue::new(v).speed(0.05)).changed();
                        }
                    });
                    ui.end_row();
                }
                ui.label("");
                changed |= ui.checkbox(&mut light.night, "At night only").changed();
                ui.end_row();
            });
            hint(ui, "x, y (up) and z from the prop's origin, before it's turned. Lamps light the Night preview, or always with Lamps on.");
            ui.horizontal(|ui| {
                if p.light.is_none() {
                    let give = ui.button("Give it this light");
                    mark("uiLightGive", &give);
                    changed |= give.clicked();
                } else if ui.button("Remove the light").clicked() {
                    remove = true;
                }
            });
        });
        if remove {
            self.change_prop(&id, |p| p.light = None);
            self.assets.light_edit = None;
        } else if changed {
            self.change_prop(&id, move |p| p.light = Some(light));
        }
        if !open {
            self.assets.light_edit = None;
        }
    }

    /// The window where a creature's drops are set: each a droppable item, its chance, how
    /// many come and the prospecting it takes; the content check's words on them under them.
    pub(super) fn drops_window(&mut self, ui: &mut egui::Ui) {
        crate::platform::set_hook("dropsedit", self.assets.drops_edit.as_deref().unwrap_or(""));
        let Some(id) = self.assets.drops_edit.clone() else { return };
        let Some(c) = self.content.creatures.get(&id).cloned() else {
            self.assets.drops_edit = None;
            return;
        };
        let checked = self.drop_checked();
        let at = format!("creatures/{id}: drops");
        let lines: Vec<&String> = checked.iter().filter(|p| p.starts_with(&at)).collect();
        crate::platform::set_hook("dropproblems", &lines.len().to_string());
        crate::platform::set_hook("droprows", &c.drops.len().to_string());
        // the items a drop may name: the droppable ones (a drop naming another stays listed,
        // so it shows as it is, the check saying what's wrong)
        let droppable: Vec<(String, String)> = self.content.items.iter().filter(|i| i.droppable()).map(|i| (i.id.clone(), i.name.clone())).collect();
        crate::platform::set_hook("droppable", &droppable.iter().map(|(id, _)| id.as_str()).collect::<Vec<_>>().join(","));
        let changed_mark = self.review_changes("creatures", &id, "drops");
        let mut drops = c.drops.clone();
        let mut open = true;
        egui::Window::new(format!("Drops of {}", c.name)).id(egui::Id::new("drops-edit")).open(&mut open).collapsible(false).resizable(false).show(ui.ctx(), |ui| {
            hint(ui, "Each drop is rolled on its own when the creature is beaten (not caught). Its chance is at a prospecting of 100; more raises it, never past 100%.");
            super::section_with(ui, "Drops", changed_mark);
            let mut gone = None;
            if drops.is_empty() {
                hint(ui, "It drops nothing.");
            } else {
                egui::Grid::new("drops-grid").num_columns(5).spacing([10.0, 4.0]).show(ui, |ui| {
                    for h in ["Item", "Chance", "How many", "Prospecting", ""] {
                        ui.label(RichText::new(h).strong().size(11.5));
                    }
                    ui.end_row();
                    for (k, d) in drops.iter_mut().enumerate() {
                        let shown = droppable.iter().find(|(i, _)| *i == d.item).map_or(d.item.clone(), |(_, name)| name.clone());
                        let r = egui::ComboBox::from_id_salt(("drop-item", k)).selected_text(shown).width(130.0).show_ui(ui, |ui| {
                            for (item, name) in &droppable {
                                let r = ui.selectable_value(&mut d.item, item.clone(), name);
                                mark(&format!("uiDropItem_{k}_{item}"), &r);
                            }
                        });
                        mark(&format!("uiDropPick_{k}"), &r.response);
                        let r = ui.add(egui::DragValue::new(&mut d.rate).range(0.0..=1000.0).speed(0.1).suffix(" %")).on_hover_text("More than 0, at most 100");
                        mark(&format!("uiDropRate_{k}"), &r);
                        ui.horizontal(|ui| {
                            ui.add(egui::DragValue::new(&mut d.count[0]).range(0..=999)).on_hover_text("The least");
                            ui.label("to");
                            ui.add(egui::DragValue::new(&mut d.count[1]).range(0..=999)).on_hover_text("The most");
                        });
                        ui.add(egui::DragValue::new(&mut d.min_prospecting).range(0..=9999)).on_hover_text("The team's prospecting it takes to drop at all (0: none)");
                        let x = ui.small_button("×").on_hover_text("Take this drop out");
                        mark(&format!("uiDropRemove_{k}"), &x);
                        if x.clicked() {
                            gone = Some(k);
                        }
                        ui.end_row();
                    }
                });
            }
            if let Some(k) = gone {
                drops.remove(k);
            }
            // (a new drop: the first droppable item it doesn't drop yet, at 10%)
            let next = droppable.iter().find(|(i, _)| !drops.iter().any(|d| d.item == *i)).map(|(i, _)| i.clone());
            let add = ui.add_enabled(next.is_some(), egui::Button::new("Add a drop"));
            mark("uiDropAdd", &add);
            if add.clicked() {
                drops.push(content::ItemDrop { item: next.unwrap_or_default(), rate: 10.0, ..Default::default() });
            }
            for p in &lines {
                problem(ui, p);
            }
        });
        if drops != c.drops {
            self.change_creature(&id, move |c| c.drops = drops);
        }
        if !open {
            self.assets.drops_edit = None;
        }
    }

    // ------------------------------------------------------------ saving

    /// Writes the props, creatures and items changed here: into their space on the desktop, as
    /// downloads in the browser (with the models dropped there).
    pub(super) fn save_assets(&mut self) {
        let ids: Vec<String> = self.assets.dirty.iter().cloned().collect();
        let creatures: Vec<String> = self.assets.creatures_dirty.iter().cloned().collect();
        let items: Vec<String> = self.assets.items_dirty.iter().cloned().collect();
        let (mut done, mut done_creatures, mut done_items) = (0, 0, 0);
        let mut errors = vec![];
        let plural = |n: usize| if n == 1 { "" } else { "s" };
        #[cfg(not(target_arch = "wasm32"))]
        {
            let root = std::path::PathBuf::from(std::env::var("GAME_ROOT").unwrap_or_else(|_| ".".into()));
            for id in &ids {
                let Some(e) = self.content.props.entry(id) else { continue };
                match content::disk::save(&root, e.space, &e.value) {
                    Ok(_) => done += 1,
                    Err(err) => errors.push(err),
                }
            }
            for id in &creatures {
                let Some(e) = self.content.creatures.entry(id) else { continue };
                match content::disk::save(&root, e.space, &e.value) {
                    Ok(_) => done_creatures += 1,
                    Err(err) => errors.push(err),
                }
            }
            for id in &items {
                let Some(e) = self.content.items.entry(id) else { continue };
                match content::disk::save(&root, e.space, &e.value) {
                    Ok(_) => done_items += 1,
                    Err(err) => errors.push(err),
                }
            }
            self.assets.seen = snapshot(&root);
            self.status = format!("Saved {done} prop{}", plural(done));
            if done_creatures > 0 {
                self.status = format!("{} and {done_creatures} creature{}", self.status, plural(done_creatures));
            }
            if done_items > 0 {
                self.status = format!("{} and {done_items} item{}", self.status, plural(done_items));
            }
        }
        #[cfg(target_arch = "wasm32")]
        {
            use super::saving::{browser_save, browser_save_record};
            for id in &ids {
                let Some(e) = self.content.props.entry(id) else { continue };
                match browser_save_record(e.space, &e.value, &format!("{id}.json")) {
                    Ok(_) => done += 1,
                    Err(err) => errors.push(err),
                }
            }
            for id in &creatures {
                let Some(e) = self.content.creatures.entry(id) else { continue };
                match browser_save_record(e.space, &e.value, &format!("{id}.json")) {
                    Ok(_) => done_creatures += 1,
                    Err(err) => errors.push(err),
                }
            }
            for id in &items {
                let Some(e) = self.content.items.entry(id) else { continue };
                match browser_save_record(e.space, &e.value, &format!("{id}.json")) {
                    Ok(_) => done_items += 1,
                    Err(err) => errors.push(err),
                }
            }
            let models = std::mem::take(&mut self.assets.new_models);
            for (path, bytes) in &models {
                let name = path.rsplit('/').next().unwrap_or(path);
                if let Err(err) = browser_save(path, name, bytes.clone(), "model/gltf-binary") {
                    errors.push(err);
                }
            }
            if super::saving::keeps() {
                self.status = format!("Saved {done} prop record{} and {} model{} in this browser", plural(done), models.len(), plural(models.len()));
                if done_creatures > 0 {
                    self.status = format!("{}, and {done_creatures} creature record{}", self.status, plural(done_creatures));
                }
                if done_items > 0 {
                    self.status = format!("{}, and {done_items} item record{}", self.status, plural(done_items));
                }
            } else {
                self.status = format!("Downloaded {done} prop record{} (into <space>/data/props/) and {} model{} (into <space>/assets/models/)", plural(done), models.len(), plural(models.len()));
                if done_creatures > 0 {
                    self.status = format!("{}, {done_creatures} creature record{} (into <space>/data/creatures/)", self.status, plural(done_creatures));
                }
                if done_items > 0 {
                    self.status = format!("{}, {done_items} item record{} (into <space>/data/items/)", self.status, plural(done_items));
                }
            }
        }
        if errors.is_empty() {
            self.assets.dirty.clear();
            self.assets.creatures_dirty.clear();
            self.assets.items_dirty.clear();
        } else {
            self.status = format!("{} · not saved: {}", self.status, errors.join("; "));
        }
    }

    // ------------------------------------------------------------ files dropped in

    /// Files hovering or dropped on the window: the browser opens, models become props.
    /// While the Requests window is open, pictures go to it instead.
    pub(super) fn take_drops(&mut self, ctx: &egui::Context) {
        let (hovered, files, pos) = ctx.input(|i| (i.raw.hovered_files.clone(), i.raw.dropped_files.clone(), i.pointer.latest_pos()));
        let to_requests = self.requests.open;
        let (pictures, others): (Vec<_>, Vec<_>) = hovered.iter().partition(|h| to_requests && requests::hovered_picture(h));
        self.requests.hovering = !pictures.is_empty();
        let hovering = !others.is_empty();
        if hovering {
            self.assets.open = true;
        }
        self.assets.hovering = hovering;
        let (pictures, files): (Vec<_>, Vec<_>) = files.into_iter().partition(|f| to_requests && requests::is_picture(&f.path().to_string_lossy()));
        if !pictures.is_empty() {
            self.requests.take(pictures);
        }
        if !files.is_empty() {
            self.assets.open = true;
            // the folder under the pointer, else the one shown
            let under = pos.and_then(|p| self.assets.rows.iter().find(|(_, r)| r.contains(p)).map(|(f, _)| f.clone()));
            self.assets.drop_to = under.or_else(|| self.assets.folder.clone()).unwrap_or_else(|| IMPORTED.into());
            platform::read_dropped(files, &self.assets.dropped);
        }
        let arrived = std::mem::take(&mut *self.assets.dropped.lock().unwrap());
        for (name, bytes) in arrived {
            match bytes {
                Ok(b) => self.add_model(&name, b),
                Err(e) => self.status = format!("{name}: {e}"),
            }
        }
    }

    /// A model file made into a prop: its size measured, in the folder it was dropped on.
    pub(super) fn add_model(&mut self, name: &str, bytes: Vec<u8>) {
        let lower = name.to_lowercase();
        let ext = if lower.ends_with(".glb") {
            "glb"
        } else if lower.ends_with(".gltf") {
            "gltf"
        } else if requests::is_picture(name) {
            self.status = format!("{name}: only glTF models (.glb, .gltf) become props; for a model made from a picture, drop it on the Requests window");
            return;
        } else {
            self.status = format!("{name}: only glTF models (.glb, .gltf) become props");
            return;
        };
        let stem = &name[..name.len() - ext.len() - 1];
        let base = match slug(stem) {
            s if s.is_empty() => "model".to_string(),
            s => s,
        };
        let mut id = base.clone();
        let mut n = 2;
        while self.content.props.contains(&id) {
            id = format!("{base}_{n}");
            n += 1;
        }
        let model = match load_model(&bytes, &format!("dropped/{id}")) {
            Ok(m) => m,
            Err(e) => {
                self.status = format!("{name}: not a model I can read ({e})");
                return;
            }
        };
        let size = model.max - model.min;
        let folder = self.assets.drop_to.clone();
        let space = if self.assets.to_temporary { Space::Temporary } else { Space::Content };
        let file = format!("models/{id}.{ext}");
        let prop = Prop {
            id: id.clone(),
            name: title(stem),
            category: category_for(&folder).into(),
            footprint: [size.x.ceil().clamp(1.0, 32.0) as u8, size.z.ceil().clamp(1.0, 32.0) as u8],
            height: ((size.y as f64 * 20.0).round() / 20.0).max(0.05),
            blocks: true,
            model: Some(file.clone()),
            // its first light (a lamp made in Blender lights up here too)
            light: model.lights.first().cloned(),
            // (dropped on Creatures: a creature's model, under its Models)
            folders: vec![if folder == CREATURES { CREATURE_MODELS.to_string() } else { folder.clone() }],
            ..Default::default()
        };
        let note = world::gltf_in::extras_note(&model);
        let path = space.asset(&file);
        #[cfg(not(target_arch = "wasm32"))]
        {
            let root = std::path::PathBuf::from(std::env::var("GAME_ROOT").unwrap_or_else(|_| ".".into()));
            let full = root.join(&path);
            let written = full.parent().map(std::fs::create_dir_all).unwrap_or(Ok(())).and_then(|_| std::fs::write(&full, &bytes)).map_err(|e| e.to_string());
            let saved = written.and_then(|_| content::disk::save(&root, space, &prop));
            if let Err(e) = saved {
                self.status = format!("{name}: not added ({e})");
                return;
            }
            self.assets.seen = snapshot(&root);
            self.status = format!("Added {}: {path} and {}/data/props/{id}.json, in {folder}", prop.name, space.dir());
        }
        #[cfg(target_arch = "wasm32")]
        {
            self.assets.new_models.push((path.clone(), bytes.clone()));
            self.assets.dirty.insert(id.clone());
            self.status = if super::saving::keeps() {
                format!("Added {} to {folder}: its record and model are saved with the rest", prop.name)
            } else {
                format!("Added {} to {folder}: save to download its record and model", prop.name)
            };
        }
        self.files.insert(&path, bytes);
        if !note.is_empty() {
            self.status = format!("{} · {note}", self.status);
        }
        let mid = (model.min + model.max) * 0.5;
        if mid.x.abs() > 0.25 || mid.z.abs() > 0.25 || model.min.y.abs() > 0.1 {
            self.status = format!(
                "{} · its middle is {:.2}, {:.2} off the origin and its bottom at {:.2}: centre it in Blender (the add-on's Add to project does), or it stands off its cells",
                self.status, mid.x, mid.z, model.min.y
            );
        }
        let mut c = (*self.content).clone();
        c.props.put(prop, space);
        c.sort();
        self.content = Arc::new(c);
        self.assets.made.remove(&folder);
        self.assets.folder = Some(folder);
        self.prop = Some(id);
        self.ensure_creatures();
        crate::platform::set_hook("dropped", name);
    }

    /// A file a request's run made in the cloud (the browser's): a prop's record into the
    /// content (the same prop made again replaced, its model read again), a model into the
    /// editor's files; saved with the rest, as a model dropped on the page is.
    #[cfg(target_arch = "wasm32")]
    pub(super) fn take_made(&mut self, path: &str, bytes: Vec<u8>) {
        // (a run's own: a prop's record or its model, nothing else of the game's)
        if !requests::may_write(path) {
            return;
        }
        if let Some((space, rel)) = crate::keep::record_of(path) {
            if rel.starts_with("props/") {
                match serde_json::from_slice::<Prop>(&bytes) {
                    Ok(prop) => {
                        let id = prop.id.clone();
                        let mut c = (*self.content).clone();
                        c.props.put(prop, space);
                        c.sort();
                        self.content = Arc::new(c);
                        self.assets.dirty.insert(id.clone());
                        self.models.remove(&id);
                        self.model_failed.remove(&id);
                        self.ensure_creatures();
                    }
                    Err(e) => self.status = format!("{path}: {e}"),
                }
            }
            return;
        }
        self.files.insert(path, bytes.clone());
        self.assets.new_models.push((path.to_string(), bytes));
    }

    // ------------------------------------------------------------ watching the disk

    /// The desktop: what changed on disk among the props' records and models shows at once.
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn watch_assets(&mut self, now: f64) {
        if now < self.assets.next_look {
            return;
        }
        self.assets.next_look = now + 1000.0;
        let root = std::path::PathBuf::from(std::env::var("GAME_ROOT").unwrap_or_else(|_| ".".into()));
        let seen = snapshot(&root);
        if self.assets.seen.is_empty() || seen == self.assets.seen {
            self.assets.seen = seen;
            return;
        }
        let before: std::collections::HashMap<_, _> = self.assets.seen.iter().cloned().collect();
        let now_set: std::collections::HashSet<_> = seen.iter().map(|(p, _)| p.clone()).collect();
        let mut changed: Vec<std::path::PathBuf> = seen.iter().filter(|(p, t)| before.get(p) != Some(t)).map(|(p, _)| p.clone()).collect();
        changed.extend(before.keys().filter(|p| !now_set.contains(*p)).cloned());
        self.assets.seen = seen;
        if changed.iter().any(|p| p.extension().map(|e| e == "json").unwrap_or(false)) {
            // the records again, but those changed here and not saved yet
            let disk = content::disk::load(&root);
            let mut c = (*self.content).clone();
            let keep: Vec<_> = self.assets.dirty.iter().filter_map(|id| c.props.entry(id).cloned()).collect();
            c.props = disk.props;
            for e in keep {
                c.props.put(e.value, e.space);
            }
            c.sort();
            self.content = Arc::new(c);
            // a creature's model come in (a request's run done): its record, written at once
            for id in self.ensure_creatures() {
                let Some(e) = self.content.creatures.entry(&id) else { continue };
                match content::disk::save(&root, e.space, &e.value) {
                    Ok(_) => {
                        self.assets.creatures_dirty.remove(&id);
                    }
                    Err(err) => self.status = format!("{}: {err}", self.status),
                }
            }
            self.assets.seen = snapshot(&root);
        }
        // the models whose files changed load again
        let content = self.content.clone();
        for e in content.props.entries() {
            let Some(m) = &e.value.model else { continue };
            let path = e.space.asset(m);
            if changed.iter().any(|c| c == &root.join(&path)) || !self.models.contains_key(&e.value.id) {
                self.models.remove(&e.value.id);
                self.model_failed.remove(&e.value.id);
                self.files.forget(&path);
            }
        }
        self.need_props = true;
        self.need_trees = true;
        self.need_buildings = true;
        self.extra_changed = true;
        self.blocked = None;
        self.swimmable = None;
        self.sea_field = None;
        let names: Vec<String> = changed.iter().filter_map(|p| p.file_name().map(|n| n.to_string_lossy().to_string())).collect();
        self.status = format!("Changed on disk, shown: {}", names.join(", "));
    }
}

/// The props' records and models on disk, with when they last changed.
#[cfg(not(target_arch = "wasm32"))]
fn snapshot(root: &std::path::Path) -> Vec<(std::path::PathBuf, std::time::SystemTime)> {
    let mut out = vec![];
    for space in Space::ALL {
        for sub in ["data/props", "assets/models"] {
            let Ok(dir) = std::fs::read_dir(root.join(space.dir()).join(sub)) else { continue };
            for e in dir.flatten() {
                if let Ok(t) = e.metadata().and_then(|m| m.modified()) {
                    out.push((e.path(), t));
                }
            }
        }
    }
    out.sort();
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Where the tests that write go: one folder in the temp dir for the process (GAME_ROOT
    /// is one for the process: each test setting its own would race the others), each test
    /// with props of its own.
    #[cfg(not(target_arch = "wasm32"))]
    fn test_root() -> std::path::PathBuf {
        let root = std::env::temp_dir().join(format!("bf-editor-tests-{}", std::process::id()));
        std::fs::create_dir_all(root.join("content/data/props")).unwrap();
        std::env::set_var("GAME_ROOT", &root);
        root
    }

    /// A prop renamed from the editor: the open map's placed props follow, the picked prop
    /// and the loaded model too, its record is written under its new id and the old one is
    /// gone from the disk; a new id that isn't one is refused, nothing changed; a name alone
    /// changes just the name.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn a_prop_renamed_in_the_editor_follows_everywhere() {
        let root = test_root();
        let mut c = content::Content::default();
        c.props.put(Prop { id: "rock".into(), name: "Rock".into(), ..Default::default() }, Space::Content);
        content::disk::save(&root, Space::Content, c.props.get("rock").unwrap()).unwrap();
        let mut ed = MapEditor::new(Arc::new(c), None, crate::platform::Files::new("."));
        ed.map.props.push(content::Placed { prop: "rock".into(), at: [2.5, 2.5], ..Default::default() });
        ed.prop = Some("rock".into());
        ed.models.insert("rock".into(), world::gltf_in::Model::default());
        assert!(!ed.rename_prop("rock", "Rock", "Boulder"), "{}", ed.status);
        assert!(ed.content.props.contains("rock") && ed.map.props[0].prop == "rock", "nothing changed: {}", ed.status);
        assert!(ed.rename_prop("rock", "Boulder", "boulder"), "{}", ed.status);
        assert!(ed.content.props.get("boulder").is_some_and(|p| p.name == "Boulder") && !ed.content.props.contains("rock"), "{}", ed.status);
        assert_eq!((ed.map.props[0].prop.as_str(), ed.prop.as_deref()), ("boulder", Some("boulder")));
        assert!(ed.models.contains_key("boulder") && !ed.models.contains_key("rock"));
        assert!(root.join("content/data/props/boulder.json").exists() && !root.join("content/data/props/rock.json").exists(), "{}", ed.status);
        assert!(ed.rename_prop("boulder", "Big boulder", "boulder"), "{}", ed.status);
        assert_eq!(ed.content.props.get("boulder").unwrap().name, "Big boulder");
    }

    /// A prop deleted from the editor: gone from the content and the open map (the placed
    /// one, the actor that looked like it looks like nothing), the picked prop and the model
    /// let go, its record gone from the disk; one that isn't, refused.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn a_prop_deleted_in_the_editor_goes_from_everywhere() {
        let root = test_root();
        let mut c = content::Content::default();
        c.props.put(Prop { id: "stone".into(), name: "Stone".into(), ..Default::default() }, Space::Content);
        content::disk::save(&root, Space::Content, c.props.get("stone").unwrap()).unwrap();
        let mut ed = MapEditor::new(Arc::new(c), None, crate::platform::Files::new("."));
        ed.map.props.push(content::Placed { prop: "stone".into(), at: [2.5, 2.5], ..Default::default() });
        ed.map.actors.push(content::Actor { id: "statue".into(), look: "prop:stone".into(), ..Default::default() });
        ed.prop = Some("stone".into());
        ed.models.insert("stone".into(), world::gltf_in::Model::default());
        assert!(ed.delete_prop("stone", false), "{}", ed.status);
        assert!(!ed.content.props.contains("stone"));
        assert!(ed.map.props.is_empty() && ed.map.actors[0].look.is_empty(), "{:?}", ed.map.actors);
        assert!(ed.prop.is_none() && !ed.models.contains_key("stone"));
        assert!(!root.join("content/data/props/stone.json").exists(), "{}", ed.status);
        assert!(!ed.delete_prop("stone", false));
    }

    /// The editor's own edits show as a review's do: a prop changed is marked modified until
    /// it's noted saved.
    #[test]
    fn own_edits_are_marked_until_saved() {
        let mut c = content::Content::default();
        c.props.put(Prop { id: "rock".into(), name: "Rock".into(), ..Default::default() }, Space::Content);
        let mut ed = MapEditor::new(Arc::new(c), None, crate::platform::Files::new("."));
        ed.refresh_edits(1000.0);
        assert!(ed.edits.is_none() && ed.review_kind("props", "rock").is_none(), "nothing changed");
        ed.change_prop("rock", |p| p.name = "Boulder".into());
        ed.refresh_edits(2000.0);
        assert_eq!(ed.review_kind("props", "rock"), Some(content::diff::Kind::Modified));
        assert!(ed.review_changes("props", "rock", "name").is_some_and(|(_, about)| about.contains("Boulder")));
        assert!(ed.changes().is_some_and(|c| c.own()));
        ed.note_saved(&["props"]);
        ed.refresh_edits(3000.0);
        assert!(ed.edits.is_none(), "saved: no marks");
    }

    /// Two droppable items, a gathered one and a creature dropping one of them.
    fn drops_fixture() -> content::Content {
        let mut c = content::Content::default();
        let item = |id: &str, source: &str| content::Item { id: id.into(), name: title(id), pocket: "items".into(), source: source.into(), price: 5, ..Default::default() };
        for i in [item("fur_tuft", "drop"), item("sprig", "drop"), item("potion", "gather")] {
            c.items.put(i, Space::Content);
        }
        let drops = vec![content::ItemDrop { item: "fur_tuft".into(), rate: 40.0, ..Default::default() }];
        c.creatures.put(Creature { id: "tumbelin".into(), name: "Tumbelin".into(), drops, ..Default::default() }, Space::Content);
        c
    }

    /// An item and a creature's drops changed in the editor: waiting to be saved, marked as
    /// the editor's own edits until noted saved, and written into their space on saving.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn items_and_drops_changed_in_the_editor_are_saved() {
        let root = test_root();
        let mut ed = MapEditor::new(Arc::new(drops_fixture()), None, crate::platform::Files::new("."));
        ed.refresh_edits(1000.0);
        ed.change_item("sprig", |i| i.price = 12);
        ed.change_creature("tumbelin", |c| c.drops.push(content::ItemDrop { item: "sprig".into(), rate: 10.0, count: [1, 2], ..Default::default() }));
        assert_eq!((ed.assets.items_dirty.len(), ed.assets.creatures_dirty.len(), ed.assets.changed()), (1, 1, 2));
        ed.refresh_edits(2000.0);
        assert_eq!(ed.review_kind("items", "sprig"), Some(content::diff::Kind::Modified));
        assert!(ed.review_changes("creatures", "tumbelin", "drops").is_some(), "the drops marked changed");
        ed.save_assets();
        assert_eq!(ed.assets.changed(), 0, "{}", ed.status);
        let item: content::Item = serde_json::from_str(&std::fs::read_to_string(root.join("content/data/items/sprig.json")).unwrap()).unwrap();
        assert_eq!(item.price, 12);
        let cr: Creature = serde_json::from_str(&std::fs::read_to_string(root.join("content/data/creatures/tumbelin.json")).unwrap()).unwrap();
        assert_eq!(cr.drops.iter().map(|d| (d.item.as_str(), d.count)).collect::<Vec<_>>(), [("fur_tuft", [1, 1]), ("sprig", [1, 2])]);
        ed.note_saved(&["props", "creatures", "items"]);
        ed.refresh_edits(3000.0);
        assert!(ed.edits.is_none(), "saved: no marks");
    }

    /// The editor shows the content check's own words on drops and items: a drop naming a
    /// gathered item, a rate past 100, and an item set gathered while a creature drops it;
    /// worked out again only when the content changes.
    #[test]
    fn the_content_checks_words_on_drops_show_in_the_editor() {
        let mut ed = MapEditor::new(Arc::new(drops_fixture()), None, crate::platform::Files::new("."));
        assert!(ed.drop_checked().is_empty(), "{:?}", ed.drop_checked());
        let first = ed.drop_checked();
        assert!(Arc::ptr_eq(&first, &ed.drop_checked()), "the same content: not checked again");
        ed.change_creature("tumbelin", |c| c.drops.push(content::ItemDrop { item: "potion".into(), rate: 120.0, ..Default::default() }));
        let lines = ed.drop_checked();
        assert!(lines.iter().any(|p| p == "creatures/tumbelin: drops \"potion\", a gatherable item (source \"gather\"): an item is dropped or gathered, never both"), "{lines:?}");
        assert!(lines.iter().any(|p| p == "creatures/tumbelin: drops \"potion\": rate 120 (a percent: more than 0, at most 100)"), "{lines:?}");
        ed.change_creature("tumbelin", |c| c.drops.truncate(1));
        ed.change_item("fur_tuft", |i| i.source = "gather".into());
        let lines = ed.drop_checked();
        assert!(lines.iter().any(|p| p.starts_with("creatures/tumbelin: drops \"fur_tuft\", a gatherable item")), "{lines:?}");
        ed.change_item("fur_tuft", |i| i.source = "drop".into());
        assert!(ed.drop_checked().is_empty());
    }

    /// The Items folder lists every item with its pickers, the creatures' Drops open their
    /// window, whose item picker lists only the droppable items.
    #[test]
    fn items_and_drops_show_in_the_asset_browser() {
        let mut ed = MapEditor::new(Arc::new(drops_fixture()), None, crate::platform::Files::new("."));
        let ctx = egui::Context::default();
        crate::title::install_fonts(&ctx);
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1400.0, 900.0));
        let frame = |ed: &mut MapEditor| {
            crate::platform::clear_hooks();
            let mut out = ctx.run_ui(egui::RawInput { screen_rect: Some(screen), ..Default::default() }, |ui| {
                ed.assets_panel(ui);
                ed.drops_window(ui);
            });
            out.textures_delta.clear();
        };
        ed.assets.folder = Some(ITEMS.into());
        frame(&mut ed);
        assert_eq!(crate::platform::hook("shown").as_deref(), Some("fur_tuft,sprig,potion"));
        assert!(crate::platform::hook("uiCost_sprig").is_some() && crate::platform::hook("uiSource_potion_gathered").is_some() && crate::platform::hook("uiPocketPick_fur_tuft").is_some());
        ed.assets.folder = Some(CREATURES.into());
        frame(&mut ed);
        assert!(crate::platform::hook("uiDrops_tumbelin").is_some());
        ed.assets.drops_edit = Some("tumbelin".into());
        frame(&mut ed);
        assert_eq!(crate::platform::hook("droprows").as_deref(), Some("1"));
        assert_eq!(crate::platform::hook("droppable").as_deref(), Some("fur_tuft,sprig"), "never the gathered potion");
        assert!(crate::platform::hook("uiDropAdd").is_some() && crate::platform::hook("uiDropRate_0").is_some());
    }

    #[test]
    fn names_from_files() {
        assert_eq!(slug("Garden Lamp"), "garden_lamp");
        assert_eq!(slug("  Old--Tree.v2 "), "old_tree_v2");
        assert_eq!(slug("***"), "");
        assert_eq!(title("stone_well-2"), "Stone well 2");
        assert_eq!(title(""), "Model");
    }

    #[test]
    fn folders_hold_their_subfolders() {
        let p = Prop { folders: vec!["Buildings/Inside".into()], ..Default::default() };
        assert!(in_folder(&p, "Buildings/Inside"));
        assert!(in_folder(&p, "Buildings"));
        assert!(!in_folder(&p, "Buildings/In"));
        assert!(!in_folder(&p, "Nature"));
        // no folders of its own: its category's (grass grows anywhere: Nature, not Town)
        let tree = Prop { category: "tree".into(), ..Default::default() };
        assert!(in_folder(&tree, "Nature"));
        let grass = Prop { category: "grass".into(), ..Default::default() };
        assert!(in_folder(&grass, "Nature") && !in_folder(&grass, "Town"));
    }

    #[test]
    fn the_watch_sees_a_change() {
        let root = std::env::temp_dir().join(format!("bf-assets-{}", std::process::id()));
        let props = root.join("content").join("data").join("props");
        std::fs::create_dir_all(&props).unwrap();
        std::fs::write(props.join("a.json"), "{}").unwrap();
        let before = snapshot(&root);
        assert_eq!(before.len(), 1);
        std::fs::write(props.join("b.json"), "{}").unwrap();
        let after = snapshot(&root);
        assert_eq!(after.len(), 2);
        assert_ne!(before, after);
        std::fs::remove_dir_all(&root).ok();
    }

    /// A frame of the asset browser (the folder shown), or of a placed prop's panel, `events`
    /// in it.
    fn browse(ctx: &egui::Context, ed: &mut MapEditor, panel: Option<&str>, events: Vec<egui::Event>) {
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1600.0, 1200.0));
        let mut out = ctx.run_ui(egui::RawInput { events, screen_rect: Some(screen), ..Default::default() }, |ui| match panel {
            Some(id) => ed.prop_settings(ui, id),
            None => ed.asset_table(ui),
        });
        out.textures_delta.clear();
    }

    /// A click on a marked widget, as a pointer makes it: over it and down, then up.
    fn click(ctx: &egui::Context, ed: &mut MapEditor, panel: Option<&str>, name: &str) {
        browse(ctx, ed, panel, vec![]);
        let at = crate::platform::hook(name).unwrap_or_else(|| panic!("{name} isn't drawn"));
        let (x, y) = at.split_once(',').unwrap();
        let pos = egui::pos2(x.parse().unwrap(), y.parse().unwrap());
        let button = |pressed| egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE };
        browse(ctx, ed, panel, vec![egui::Event::PointerMoved(pos), button(true)]);
        browse(ctx, ed, panel, vec![button(false)]);
    }

    /// The models the requests made are drawn toon, always: their toon tag in the asset browser
    /// lit and locked (a request's prop and its variants', every tile of its set of floor
    /// tiles, the creature its model stands for, a placed one's panel), whatever's clicked; a
    /// hand-made prop's still switches either way, and a request's model from before that isn't
    /// toon can be made toon, never made not toon again.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn a_requests_models_stay_toon() {
        let root = std::env::temp_dir().join(format!("bf-toon-locked-{}", std::process::id()));
        for (id, record) in [
            ("lock_toad", r#"{ "name": "Lock toad", "kind": "character", "variety": "creature", "status": "done", "prop": "lock_toad", "variant_props": ["lock_toad_variant_2"] }"#),
            ("lock_ruins", r#"{ "name": "Lock ruins", "kind": "floor", "status": "done", "prop": "lock_ruins_slab" }"#),
            ("lock_lamp", r#"{ "name": "Lock lamp", "kind": "prop", "status": "in_progress", "prop": "lock_lamp" }"#),
            ("lock_vase", r#"{ "name": "Lock vase", "kind": "prop" }"#),
        ] {
            std::fs::create_dir_all(root.join("private/requests").join(id)).unwrap();
            std::fs::write(root.join("private/requests").join(id).join("request.json"), record).unwrap();
        }
        let mut c = content::Content::default();
        let tile = |set: &str| Some(content::FloorTile { set: set.into(), ..Default::default() });
        for (id, category, toon, floor) in [
            ("lock_toad", "creature", true, None),
            ("lock_toad_variant_2", "creature", true, None),
            ("lock_ruins_slab", "floor", true, tile("lock_ruins")),
            ("lock_ruins_step", "floor", true, tile("lock_ruins")),
            ("lock_lamp", "decoration", false, None),
            ("lock_barrel", "decoration", false, None),
            ("lock_tiles", "floor", true, tile("lock_tiles")),
        ] {
            c.props.put(Prop { id: id.into(), name: id.into(), category: category.into(), footprint: [1, 1], toon, floor, ..Default::default() }, Space::Content);
        }
        let mut ed = MapEditor::new(Arc::new(c), None, crate::platform::Files::new("."));
        ed.requests = requests::Requests::at(&root);
        assert_eq!(
            ed.requests.made_props(&ed.content).into_iter().collect::<Vec<_>>(),
            ["lock_lamp", "lock_ruins_slab", "lock_ruins_step", "lock_toad", "lock_toad_variant_2"],
            "each request's prop, its variants, its set's every tile; none of one not made, nor a hand-made set's"
        );
        let ctx = egui::Context::default();
        crate::title::install_fonts(&ctx);
        let toon = |ed: &MapEditor, id: &str| ed.content.props.get(id).unwrap().toon;
        for id in ["lock_toad", "lock_toad_variant_2", "lock_ruins_slab", "lock_ruins_step"] {
            click(&ctx, &mut ed, None, &format!("uiToon_{id}"));
            assert!(toon(&ed, id), "{id}: a request's model stays toon");
        }
        click(&ctx, &mut ed, None, "uiToon_lock_barrel");
        assert!(toon(&ed, "lock_barrel"), "a hand-made prop made toon");
        click(&ctx, &mut ed, None, "uiToon_lock_barrel");
        assert!(!toon(&ed, "lock_barrel"), "and not toon again");
        click(&ctx, &mut ed, None, "uiToon_lock_tiles");
        assert!(!toon(&ed, "lock_tiles"), "a hand-made set's tile switches too");
        click(&ctx, &mut ed, None, "uiToon_lock_lamp");
        assert!(toon(&ed, "lock_lamp"), "a request's model from before that wasn't toon: made toon");
        click(&ctx, &mut ed, None, "uiToon_lock_lamp");
        assert!(toon(&ed, "lock_lamp"), "then locked");
        // a placed one's panel, and the creature a request's model stands for (made with it)
        click(&ctx, &mut ed, Some("lock_toad"), "uiPropToon");
        assert!(toon(&ed, "lock_toad"), "its panel's toon tag locked too");
        ed.assets.folder = Some(CREATURES.into());
        click(&ctx, &mut ed, None, "uiToon_lock_toad");
        assert!(ed.content.creatures.get("lock_toad").is_some_and(|c| c.toon), "the creature its model stands for, toon still");
        std::fs::remove_dir_all(&root).ok();
    }
}
