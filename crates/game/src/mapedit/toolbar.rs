//! The Build tool's toolbar: a row of frosted buttons at the bottom centre of the view, over it
//! (not a pane), while the tool is on the blocks (no old-style building open). Left to right: the
//! places (Walls, Floor, Doors and windows, Roof, Erase), then one level up, the level (a click:
//! back to 0) and one level down. Each has a key (W F D R X, PageUp and PageDown), read in `keys`
//! after the stand-in's walk has returned, so they never clash with its keys or the game's
//! buttons. It slides up from under the view in 0.2 s when the tool is picked, and down again.

use egui::{Align2, Color32, Id, Order, Pos2, Sense, Vec2};

use super::blocks::BuildPlace;
use super::{MapEditor, Tool};
use crate::layout;

/// How long the toolbar takes to slide in or out (the HUD's panels': `play_hud::OPEN_S`).
const SLIDE_S: f32 = 0.2;

/// The places' keys, in the toolbar's order.
pub(super) const KEYS: [(egui::Key, BuildPlace); 5] = [(egui::Key::W, BuildPlace::Walls), (egui::Key::F, BuildPlace::Floor), (egui::Key::D, BuildPlace::Openings), (egui::Key::R, BuildPlace::Roof), (egui::Key::X, BuildPlace::Erase)];

/// The level buttons' tooltips ("key · what", as the tools').
const UP_TIP: &str = "PageUp · One level up (also +, Ctrl+wheel)";
const DOWN_TIP: &str = "PageDown · One level down (also -, Ctrl+wheel)";

impl BuildPlace {
    fn icon(self) -> egui::ImageSource<'static> {
        match self {
            BuildPlace::Walls => egui::include_image!("../../icons/wall.svg"),
            BuildPlace::Floor => egui::include_image!("../../icons/floor.svg"),
            BuildPlace::Openings => egui::include_image!("../../icons/opening.svg"),
            BuildPlace::Roof => egui::include_image!("../../icons/roof.svg"),
            BuildPlace::Erase => egui::include_image!("../../icons/erase.svg"),
        }
    }

    /// Its key's name: "W", "F", ...
    fn key_name(self) -> &'static str {
        KEYS.iter().find(|k| k.1 == self).map_or("", |k| k.0.name())
    }

    /// Its tooltip: its key and what it does, or when it arrives.
    pub(super) fn tip(self) -> String {
        let what = match (self, self.arriving()) {
            (_, Some(when)) => format!("{}: {}", self.name(), when.to_lowercase()),
            (BuildPlace::Walls, None) => "Walls: click a face to add a block; drag on the ground (or on tops at the working level) for a footprint, up from other tops to raise them, from a side for a run. Alt: pin the pieces round a block".into(),
            (BuildPlace::Floor, None) => "Floor: paint the flooring picked in the Build panel on the cells; a set lays itself to fit. On the ground: floors higher up arrive with their own card".into(),
            (BuildPlace::Roof, None) => "Roof: click a roof piece for the next shape that fits there, and keep it; Shift+click lets the solver choose again. More roof shapes arrive with the kit's own card".into(),
            (BuildPlace::Openings, None) => "Doors and windows: click a wall to put the one picked in the Build panel, anywhere along it; drag one to move it. Shift: snap to quarter cells, the wall's middle, the sill, a neighbour".into(),
            (BuildPlace::Erase, None) => "Erase: click a door or window, or a block, to take it out; drag to take out every block crossed, at the height the pointer is on".into(),
        };
        format!("{} · {what}", self.key_name())
    }
}

impl MapEditor {
    /// The toolbar is out: the Build tool, no old-style building open.
    pub(super) fn toolbar_shown(&self) -> bool {
        self.tool == Tool::Build && self.draft.is_none()
    }

    /// A place picked, by its button or its key: one that's arriving later is said, not picked.
    pub(super) fn pick_place(&mut self, place: BuildPlace) {
        match place.arriving() {
            Some(when) => self.status = format!("Build: {}: {}", place.name(), when.to_lowercase()),
            None => (self.blocks.place, self.blocks.pin) = (place, false),
        }
    }

    /// The toolbar's keys, while it's out (the caller has returned while the stand-in walks).
    pub(super) fn toolbar_keys(&mut self, pressed: impl Fn(egui::Key) -> bool) {
        if !self.toolbar_shown() {
            return;
        }
        for (k, place) in KEYS {
            if pressed(k) {
                self.pick_place(place);
            }
        }
    }

    /// The toolbar over the view, sliding in or out; marks `uiBuild<Place>`, `uiBuildUp`,
    /// `uiBuildLevel` and `uiBuildDown`, and the hook `buildbar` ("open", "sliding" or nothing).
    pub(super) fn build_toolbar(&mut self, ctx: &egui::Context) {
        let shown = self.toolbar_shown();
        let open = ctx.animate_bool_with_time(Id::new("build-toolbar-open"), shown, SLIDE_S);
        crate::platform::set_hook("buildbar", if open >= 1.0 { "open" } else if open > 0.0 { "sliding" } else { "" });
        let view = self.viewport;
        if open <= 0.0 || !view.is_positive() {
            return;
        }
        // the editor's picture has no frosted copy: the glass is the plain veil
        layout::set_frost(None);
        let eased = 1.0 - (1.0 - open) * (1.0 - open);
        let below = (1.0 - eased) * (layout::BUTTON + layout::MARGIN + 8.0);
        let at = Pos2::new(view.center().x, view.bottom() - layout::MARGIN + below);
        let (mut picked, mut level) = (None, None);
        egui::Area::new(Id::new("build-toolbar"))
            .order(Order::Foreground)
            .pivot(Align2::CENTER_BOTTOM)
            .fixed_pos(at)
            .interactable(shown)
            .show(ctx, |ui| {
                // it slides out under the view's edge, not over what's below it
                ui.set_clip_rect(view);
                ui.spacing_mut().item_spacing = Vec2::splat(layout::GAP);
                ui.horizontal(|ui| {
                    let mut row = layout::Row { ui, stops: vec![], enabled: shown };
                    for place in BuildPlace::ALL {
                        let lit = self.blocks.place == place && !self.blocks.pin;
                        let r = row.button_with(place.icon(), place.mark(), shown && place.arriving().is_none(), lit).on_hover_text(place.tip());
                        if lit {
                            layout::ring_on(row.ui.painter(), r.rect);
                        }
                        if r.clicked() {
                            picked = Some(place);
                        }
                    }
                    let r = row.button_with(egui::include_image!("../../icons/level_up.svg"), "uiBuildUp", shown && self.level < self.max_level, false).on_hover_text(UP_TIP);
                    if r.clicked() {
                        level = Some(self.step_level(true));
                    }
                    // the level, on glass of its own: a click goes back to 0
                    let (rect, r) = row.ui.allocate_exact_size(Vec2::new(layout::BUTTON * 0.8, layout::BUTTON), if shown { Sense::click() } else { Sense::hover() });
                    let hover = row.ui.ctx().animate_bool_with_time(r.id, shown && r.hovered(), 0.15);
                    layout::frosted(row.ui.painter(), rect, layout::RADIUS, hover);
                    let text = if self.level == 0 { "0".to_string() } else { format!("{:+}", self.level) };
                    let color = match super::level_text(self.level) {
                        (_, Some(c)) => c,
                        _ => Color32::WHITE,
                    };
                    row.ui.painter().text(rect.center(), Align2::CENTER_CENTER, text, crate::title::menu_font(20.0), color);
                    row.stop("uiBuildLevel", rect);
                    if r.on_hover_text(format!("Level {}: {:.1} cells up · click: back to 0", self.level, self.level as f32 * self.level_height)).clicked() {
                        level = Some(0);
                    }
                    let r = row.button_with(egui::include_image!("../../icons/level_down.svg"), "uiBuildDown", shown && self.level > self.min_level, false).on_hover_text(DOWN_TIP);
                    if r.clicked() {
                        level = Some(self.step_level(false));
                    }
                });
            });
        if let Some(place) = picked {
            self.pick_place(place);
        }
        if let Some(l) = level {
            (self.level, self.abyss) = (l, false);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;
    use std::sync::Arc;

    fn editor() -> MapEditor {
        let c = content::disk::load(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."));
        let dir = std::env::temp_dir().join("battle-frontier-toolbar");
        let mut ed = MapEditor::new(Arc::new(c), None, crate::platform::Files::new(dir.to_str().unwrap()));
        ed.map = world::WorldMap::new("toolbar_field", "Toolbar field", 12, 10, "grass");
        ed.welcome = false;
        ed
    }

    /// A frame of the editor's keys with `key` pressed, then one with it let go.
    fn key(ed: &mut MapEditor, ctx: &egui::Context, key: egui::Key) {
        let event = |pressed| egui::Event::Key { key, physical_key: None, pressed, repeat: false, modifiers: egui::Modifiers::NONE };
        let mut out = ctx.run_ui(egui::RawInput { events: vec![event(true)], ..Default::default() }, |ui| ed.keys(ui.ctx()));
        out.textures_delta.clear();
        let mut out = ctx.run_ui(egui::RawInput { events: vec![event(false)], ..Default::default() }, |_| {});
        out.textures_delta.clear();
    }

    /// What a key could change in the editor, to tell whether it did anything.
    fn state(ed: &MapEditor) -> String {
        format!("{:?} {} {} {} {} {:?} {:?} {:?} {}", ed.tool, ed.level, ed.grid, ed.undo.len(), ed.redo.len(), ed.selected, ed.cam.target, ed.blocks.place, ed.status)
    }

    /// No toolbar key is one `keys` reads already: with another tool (or the toolbar away) each
    /// does nothing at all; nor is it a digit or one of the keys the editor names. In the Build
    /// tool each picks its place (or says when it arrives), and nothing else.
    #[test]
    fn no_toolbar_key_clashes_with_the_editors_keys() {
        use egui::Key;
        let taken = [Key::Q, Key::E, Key::G, Key::Z, Key::Y, Key::S, Key::Enter, Key::Home, Key::Escape, Key::Delete, Key::Backspace, Key::PageUp, Key::PageDown, Key::Plus, Key::Minus, Key::Equals, Key::ArrowLeft, Key::ArrowRight, Key::ArrowUp, Key::ArrowDown];
        for (k, _) in KEYS {
            assert!(!taken.contains(&k) && !super::super::DIGITS.iter().any(|d| d.0 == k), "{k:?}");
        }
        let ctx = egui::Context::default();
        let mut ed = editor();
        for tool in [Tool::Select, Tool::Ground, Tool::Place, Tool::Trees, Tool::Zones, Tool::Events, Tool::Dig, Tool::Strokes, Tool::Effects] {
            ed.tool = tool;
            for (k, _) in KEYS {
                let was = state(&ed);
                key(&mut ed, &ctx, k);
                assert_eq!(state(&ed), was, "{k:?} with {tool:?}");
            }
        }
        // an old-style building open: the toolbar is away, its keys with it
        ed.start_building(None);
        let was = state(&ed);
        for (k, _) in KEYS {
            key(&mut ed, &ctx, k);
        }
        assert_eq!(state(&ed), was);
        ed.draft = None;
        // in the Build tool: each picked
        key(&mut ed, &ctx, Key::F);
        assert_eq!(ed.blocks.place, BuildPlace::Floor);
        key(&mut ed, &ctx, Key::R);
        assert_eq!(ed.blocks.place, BuildPlace::Roof);
        key(&mut ed, &ctx, Key::X);
        assert_eq!(ed.blocks.place, BuildPlace::Erase);
        key(&mut ed, &ctx, Key::D);
        assert_eq!(ed.blocks.place, BuildPlace::Openings);
        ed.blocks.pin = true;
        key(&mut ed, &ctx, Key::W);
        assert_eq!((ed.blocks.place, ed.blocks.pin, ed.tool, ed.level), (BuildPlace::Walls, false, Tool::Build, 0));
        // PageUp and PageDown step the level, as anywhere
        key(&mut ed, &ctx, Key::PageUp);
        assert_eq!(ed.level, 1);
        key(&mut ed, &ctx, Key::PageDown);
        assert_eq!(ed.level, 0);
    }

    #[test]
    fn each_place_has_its_key_in_its_tooltip() {
        assert_eq!(BuildPlace::Walls.tip(), "W · Walls: click a face to add a block; drag on the ground (or on tops at the working level) for a footprint, up from other tops to raise them, from a side for a run. Alt: pin the pieces round a block");
        assert!(BuildPlace::Floor.tip().starts_with("F · Floor: paint the flooring") && BuildPlace::Floor.tip().ends_with("arrive with their own card"));
        assert!(BuildPlace::Roof.tip().starts_with("R · Roof: click a roof piece") && BuildPlace::Roof.tip().ends_with("arrive with the kit's own card"));
        assert!(BuildPlace::Erase.tip().starts_with("X · Erase: "));
        assert!(BuildPlace::Openings.tip().starts_with("D · Doors and windows: click a wall"));
        assert_eq!(KEYS.map(|k| k.1), BuildPlace::ALL, "in the toolbar's order");
    }

    /// The toolbar slides up over the view's bottom centre when Build is picked: its seven
    /// buttons and the level marked, Walls ringed; a click on Erase or Roof picks it, on Up and
    /// Down steps the level, on the level goes back to 0, on Doors and windows picks it. It
    /// slides away with another tool, or an old-style building open.
    #[test]
    fn the_toolbar_slides_in_and_its_buttons_work() {
        let ctx = egui::Context::default();
        crate::title::install_fonts(&ctx);
        let mut ed = editor();
        ed.viewport = egui::Rect::from_min_max(egui::pos2(200.0, 40.0), egui::pos2(1200.0, 860.0));
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1400.0, 900.0));
        let mut time = 0.0;
        let mut frame = |ed: &mut MapEditor, events: Vec<egui::Event>| {
            time += 0.05;
            crate::platform::clear_hooks();
            let mut out = ctx.run_ui(egui::RawInput { events, screen_rect: Some(screen), time: Some(time), ..Default::default() }, |ui| ed.build_toolbar(ui.ctx()));
            out.textures_delta.clear();
        };
        let hook = |name: &str| crate::platform::hook(name).unwrap_or_default();
        let at = |name: &str| {
            let v: Vec<f32> = hook(name).split(',').filter_map(|s| s.parse().ok()).collect();
            assert_eq!(v.len(), 2, "{name} drawn");
            egui::pos2(v[0], v[1])
        };
        ed.tool = Tool::Select;
        frame(&mut ed, vec![]);
        assert_eq!(hook("buildbar"), "", "away with another tool");
        ed.tool = Tool::Build;
        frame(&mut ed, vec![]);
        assert_eq!(hook("buildbar"), "sliding");
        for _ in 0..6 {
            frame(&mut ed, vec![]);
        }
        assert_eq!(hook("buildbar"), "open", "in, within 0.3 s");
        let marks = ["uiBuildWalls", "uiBuildFloor", "uiBuildOpenings", "uiBuildRoof", "uiBuildErase", "uiBuildUp", "uiBuildLevel", "uiBuildDown"];
        let xs: Vec<f32> = marks.iter().map(|m| at(m).x).collect();
        assert!(xs.windows(2).all(|w| w[0] < w[1]), "left to right: {xs:?}");
        let mid = (xs[0] + xs[7]) / 2.0;
        assert!((mid - ed.viewport.center().x).abs() < 2.0, "centred on the view: {mid}");
        let y = at("uiBuildWalls").y;
        assert!(y < ed.viewport.bottom() - layout::MARGIN && y > ed.viewport.bottom() - layout::MARGIN - layout::BUTTON, "at its foot: {y}");
        let mut click = |ed: &mut MapEditor, mark: &str| {
            let pos = at(mark);
            let button = |pressed| egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE };
            frame(ed, vec![egui::Event::PointerMoved(pos)]);
            frame(ed, vec![button(true)]);
            frame(ed, vec![button(false)]);
        };
        click(&mut ed, "uiBuildErase");
        assert_eq!(ed.blocks.place, BuildPlace::Erase);
        click(&mut ed, "uiBuildOpenings");
        assert_eq!(ed.blocks.place, BuildPlace::Openings);
        click(&mut ed, "uiBuildRoof");
        assert_eq!(ed.blocks.place, BuildPlace::Roof);
        click(&mut ed, "uiBuildUp");
        click(&mut ed, "uiBuildUp");
        assert_eq!(ed.level, 2);
        click(&mut ed, "uiBuildDown");
        assert_eq!(ed.level, 1);
        click(&mut ed, "uiBuildLevel");
        assert_eq!(ed.level, 0);
        click(&mut ed, "uiBuildWalls");
        assert_eq!(ed.blocks.place, BuildPlace::Walls);
        // an old-style building open: it slides away
        ed.start_building(None);
        for _ in 0..6 {
            frame(&mut ed, vec![]);
        }
        assert_eq!(hook("buildbar"), "");
    }
}
