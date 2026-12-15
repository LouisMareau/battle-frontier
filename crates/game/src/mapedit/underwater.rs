//! Seeing under the water while editing: the top bar's Water (Auto, Normal, See-through,
//! Hidden, kept between runs) and how much of the water is drawn (`Frame::water_opacity`),
//! eased toward what the mode asks. Auto thins the water while the work is under it: a level
//! below 0, the Ground brush painting the Abyss or water, an underwater pool picked in Zones;
//! on foot it shows the water as the game does. The design: `docs/research/underwater-editing.md`.

use super::{mark, MapEditor, Tool};

/// The name the choice is kept under (`platform::store_text`).
const WATER_NAME: &str = "editor-water";

/// How much of the water is drawn when it's see-through: the floor read at any depth, the sea
/// still a tint.
pub(super) const WATER_SEE_THROUGH: f32 = 0.2;

/// How quickly the water fades to what's asked (seconds: about a third of a second to settle).
const WATER_EASE: f32 = 0.12;

/// The water's look in the editor.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum WaterMode {
    /// see-through while editing under it, else as the game shows it
    #[default]
    Auto,
    Normal,
    SeeThrough,
    Hidden,
}

impl WaterMode {
    pub const ALL: [WaterMode; 4] = [WaterMode::Auto, WaterMode::Normal, WaterMode::SeeThrough, WaterMode::Hidden];

    /// Its name where it's kept and in the `water` hook.
    pub fn name(self) -> &'static str {
        match self {
            WaterMode::Auto => "auto",
            WaterMode::Normal => "normal",
            WaterMode::SeeThrough => "clear",
            WaterMode::Hidden => "hidden",
        }
    }

    fn label(self) -> &'static str {
        match self {
            WaterMode::Auto => "Auto",
            WaterMode::Normal => "Normal",
            WaterMode::SeeThrough => "See-through",
            WaterMode::Hidden => "Hidden",
        }
    }

    fn about(self) -> &'static str {
        match self {
            WaterMode::Auto => "See-through while you work under the water (a level below 0, the Abyss or water as the Ground brush, an underwater pool picked), else as in the game",
            WaterMode::Normal => "The water as the game shows it",
            WaterMode::SeeThrough => "The water a light tint: the floor under it seen at any depth",
            WaterMode::Hidden => "No water drawn: the floor as on dry land",
        }
    }

    /// The mode kept under `text` (anything else: Auto).
    pub fn parse(text: Option<&str>) -> WaterMode {
        WaterMode::ALL.into_iter().find(|m| Some(m.name()) == text.map(str::trim)).unwrap_or_default()
    }

    /// The mode kept between runs.
    pub fn stored() -> WaterMode {
        WaterMode::parse(crate::platform::stored_text(WATER_NAME).as_deref())
    }

    /// How much of the water this mode draws: `under` when the work is under the water, `on_foot`
    /// when the map is tried on foot (Auto shows it as the game does then).
    pub fn target(self, under: bool, on_foot: bool) -> f32 {
        match self {
            WaterMode::Auto if under && !on_foot => WATER_SEE_THROUGH,
            WaterMode::Auto | WaterMode::Normal => 1.0,
            WaterMode::SeeThrough => WATER_SEE_THROUGH,
            WaterMode::Hidden => 0.0,
        }
    }
}

/// `shown` eased toward `target` over `dt` seconds (capped, so a stalled frame doesn't pop),
/// landing on it once within 0.005.
pub(super) fn ease(shown: f32, target: f32, dt: f32) -> f32 {
    let next = shown + (target - shown) * (1.0 - (-dt.clamp(0.0, 0.1) / WATER_EASE).exp());
    if (target - next).abs() < 0.005 {
        target
    } else {
        next
    }
}

/// The water drawn in the editor: the mode, and how much of it is drawn now (eased).
pub(super) struct WaterView {
    pub mode: WaterMode,
    pub shown: f32,
    /// when `shown` was last eased (ms)
    pub at: Option<f64>,
}

impl Default for WaterView {
    fn default() -> Self {
        let mode = WaterMode::stored();
        // opened as the mode asks out of water: no fade on the first frames
        WaterView { mode, shown: mode.target(false, false), at: None }
    }
}

impl MapEditor {
    /// Whether the work is under the water: a level below 0, the Ground brush painting the
    /// Abyss or a water terrain, an underwater pool picked in Zones.
    pub(super) fn editing_underwater(&self) -> bool {
        let water_brush = self.tool == Tool::Ground && (self.abyss || self.content.terrains.get(&self.terrain).is_some_and(|t| t.walk == "water" || t.water_kind().is_some()));
        self.level < 0 || water_brush || (self.tool == Tool::Zones && self.water_sel.is_some())
    }

    /// How much of the water to draw this frame (`Frame::water_opacity`), eased toward what the
    /// mode asks; the `water` hook says the mode and the value.
    pub(super) fn water_opacity(&mut self, now: f64) -> f32 {
        let target = self.water.mode.target(self.editing_underwater(), self.walker.is_some());
        let dt = self.water.at.map_or(0.0, |t| ((now - t) / 1000.0) as f32);
        self.water.at = Some(now);
        self.water.shown = ease(self.water.shown, target, dt);
        crate::platform::set_hook("water", &format!("{}:{:.2}", self.water.mode.name(), self.water.shown));
        self.water.shown
    }

    /// The top bar's Water: how the water shows while editing, kept between runs.
    pub(super) fn water_toggle(&mut self, ui: &mut egui::Ui) {
        let before = self.water.mode;
        let combo = egui::ComboBox::from_id_salt("editor-water")
            .selected_text(format!("Water: {}", before.label()))
            .show_ui(ui, |ui| {
                for m in WaterMode::ALL {
                    let item = ui.selectable_value(&mut self.water.mode, m, m.label()).on_hover_text(m.about());
                    mark(&format!("uiWater{}", m.label().replace('-', "")), &item);
                }
            });
        let combo = combo.response.on_hover_text(format!("{}\n\nSee-through and Hidden show what lies under the water; Auto does it as you work there", before.about()));
        mark("uiWater", &combo);
        if self.water.mode != before {
            let _ = crate::platform::store_text(WATER_NAME, self.water.mode.name());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each mode's water: Auto see-through only under the water and never on foot; the manual
    /// modes whatever the work.
    #[test]
    fn the_water_modes_aim_at_their_opacity() {
        use WaterMode::*;
        for on_foot in [false, true] {
            assert_eq!(Auto.target(false, on_foot), 1.0);
            for under in [false, true] {
                assert_eq!(Normal.target(under, on_foot), 1.0);
                assert_eq!(SeeThrough.target(under, on_foot), WATER_SEE_THROUGH);
                assert_eq!(Hidden.target(under, on_foot), 0.0);
            }
        }
        assert_eq!(Auto.target(true, false), WATER_SEE_THROUGH);
        assert_eq!(Auto.target(true, true), 1.0);
    }

    /// The shader's See-through (where its `water_gone` is whole: the Abyss a void, the sea's
    /// faces the seabed's rock) is the editor's, so See-through shows them as Hidden does.
    #[test]
    fn the_shader_s_see_through_is_the_editor_s() {
        let shader = include_str!("../../../render/src/shader.wgsl");
        let line = format!("const WATER_SEE_THROUGH: f32 = {WATER_SEE_THROUGH:?};");
        assert!(shader.contains(&line), "shader.wgsl has no `{line}`");
    }

    /// The choice is kept by name; anything else, or nothing, is Auto.
    #[test]
    fn the_water_mode_is_kept_by_name() {
        for m in WaterMode::ALL {
            assert_eq!(WaterMode::parse(Some(m.name())), m);
            assert_eq!(WaterMode::parse(Some(&format!(" {}\n", m.name()))), m);
        }
        assert_eq!(WaterMode::parse(None), WaterMode::Auto);
        assert_eq!(WaterMode::parse(Some("on")), WaterMode::Auto);
    }

    /// The water fades, never pops: a frame moves part of the way, a third of a second about
    /// settles it, it lands exactly on what's asked, and a stalled frame counts as a short one.
    #[test]
    fn the_water_fades_to_what_is_asked() {
        assert_eq!(ease(1.0, 0.2, 0.0), 1.0);
        let one = ease(1.0, 0.2, 1.0 / 60.0);
        assert!(one < 1.0 && one > 0.8, "{one}");
        let mut shown = 1.0;
        let mut frames = 0;
        while shown != 0.2 {
            shown = ease(shown, 0.2, 1.0 / 60.0);
            frames += 1;
            assert!(shown >= 0.2 && frames < 100);
        }
        assert!((30..=60).contains(&frames), "{frames} frames");
        assert!(ease(1.0, 0.0, 10.0) > 0.0, "a stalled frame jumps to the end");
        assert!(ease(0.0, 1.0, 1.0 / 60.0) > 0.0);
    }

    /// Auto's "under the water": a level below 0, the Ground brush painting the Abyss or water,
    /// an underwater pool picked in Zones; not the same brush in another tool.
    #[test]
    fn the_editor_knows_when_the_work_is_under_the_water() {
        let mut ed = super::super::jumps::tests::editor();
        ed.tool = Tool::Ground;
        ed.terrain = ed.map.terrain_at(0, 0).unwrap().to_string();
        let dry = ed.content.terrains.get(&ed.terrain).unwrap();
        assert!(dry.water_kind().is_none() && dry.walk != "water", "{} is dry", ed.terrain);
        ed.level = 0;
        assert!(!ed.editing_underwater());
        ed.level = -1;
        assert!(ed.editing_underwater());
        ed.level = 0;
        ed.abyss = true;
        assert!(ed.editing_underwater());
        ed.abyss = false;
        ed.terrain = "pond".into();
        assert!(ed.editing_underwater());
        ed.tool = Tool::Place;
        assert!(!ed.editing_underwater());
        ed.tool = Tool::Zones;
        ed.water_sel = Some(0);
        assert!(ed.editing_underwater());
        ed.water_sel = None;
        assert!(!ed.editing_underwater());
        // the value eases to it: see-through once settled, the game's on foot
        ed.level = -3;
        ed.water = WaterView { mode: WaterMode::Auto, shown: 1.0, at: None };
        let mut now = 0.0;
        while now < 1000.0 {
            ed.water_opacity(now);
            now += 16.0;
        }
        assert_eq!(ed.water.shown, WATER_SEE_THROUGH);
        ed.water.mode = WaterMode::Hidden;
        for _ in 0..60 {
            ed.water_opacity(now);
            now += 16.0;
        }
        assert_eq!(ed.water.shown, 0.0);
    }
}
