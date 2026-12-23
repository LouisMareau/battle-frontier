//! The map editor: a map seen from above at an angle (as the game will show it), the level
//! being worked on, and tools to paint the ground, place props, lay out tree areas and
//! build with blocks (`blocks.rs`, its toolbar in `toolbar.rs`) or old-style buildings
//! (`build.rs`).
//! Maps are content records (content/data/maps/<id>.json): saved to disk on the desktop,
//! downloaded in the browser.
//!
//! Mouse: left uses the tool, right-drag pans, middle-drag turns the view, the wheel zooms.
//! Keys: the ten digits the tools (5 and 9 both Build; Effects has none), W F D R X the Build
//! toolbar's places, PageUp/PageDown (or + and -) the level, Q/E turn (Shift: 90°), Delete,
//! Ctrl+Z / Ctrl+Y, Ctrl+S, G the grid, arrows pan, Home recentres. Walk (`walk.rs`) puts a
//! character on the map to try it on foot.

mod abilities;
pub(crate) use models::batches;
mod actors;
mod around;
mod assets;
mod build;
mod builds;
mod claude;
mod blocks;
mod detail;
mod dig;
mod dock;
mod events;
mod floors;
mod ghost;
mod growth;
mod meadow;
mod openings;
mod json;
mod jumps;
mod models;
mod post;
mod publish;
mod ramps;
mod requests;
mod review;
mod rooms;
mod saving;
mod solve;
mod sounds;
mod stream;
mod stroke_edit;
mod strokes;
mod terrains;
mod templates;
mod timeline;
mod timeline_vfx;
mod toolbar;
mod trample;
mod underwater;
mod vfx;
mod vfx_edit;
mod vfx_fields;
mod vfx_graph;
mod vfx_place;
mod vfx_preview;
mod vfx_save;
mod vfx_view;
mod walk;
mod welcome;
mod worlds;
mod zones;

use std::sync::Arc;

use content::{Chunk, Content, Placed, Space, TreeArea, CHUNK};
use egui::{Color32, PointerButton, RichText, Sense};
use glam::{Mat4, Vec2, Vec3, Vec4};
use render::map::MapVertex;
use render::scene::{Frame, Glow, Shape, ShapeKind, MAX_LIGHTS};
use rules::config::Period;
use world::mesh;
use world::WorldMap;

pub use events::Request;
pub use welcome::{Leave, WELCOME_NAME};
#[cfg(not(target_arch = "wasm32"))]
pub use models::{link_target, open_in_blender};
#[cfg(windows)]
pub use models::register_links;

/// The story as it's kept between runs: where the player stands, and the flags.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct SaveGame {
    pub map: String,
    pub at: [i32; 2],
    pub facing: f64,
    /// the floor of the building there (0: the ground)
    pub floor: usize,
    pub flags: std::collections::BTreeMap<String, i64>,
    /// who of the team fought in the last battles, and the main (the HUD's Team)
    pub team: crate::team::TeamLog,
    /// the Bag: what the player carries, in its pockets
    pub bag: crate::bag::Bag,
}

/// The save's name (`platform::store_text`).
pub const SAVE_NAME: &str = "story";

use crate::stage::lighting_at;

/// Said when a map opened had buildings the editor laid on opening it (`bake_opened`).
const LAID_ON_OPEN: &str = "its floors and railings were laid for the new map format: save it";
/// The overworld camera's usual distance from the walker (the wheel takes it from 10 to 60),
/// and how far it looks down (degrees): back and high enough to see over real-size trees.
const PLAY_DISTANCE: f32 = 28.0;
const PLAY_PITCH: f32 = 58.0;
/// At this distance the pixelation's pixels are as dense as the Options say, bigger closer,
/// smaller further (so they stay the same size on the world's things).
const PIXEL_DISTANCE: f32 = 16.0;
/// How wide the see-through cone through the trees and props in front of the walker is round
/// them, in cells.
const SEE_THROUGH: f32 = 4.0;
/// How many cells' worth of the map the undo steps may hold in all (each step is a copy).
const UNDO_CELLS: usize = 40_000_000;
/// How many points of a touchpad's Ctrl+wheel make a level step (a line's worth, as egui
/// scrolls a line on the desktop).
const WHEEL_LEVEL: f32 = 40.0;

/// Room made for a copy of a map before it's made: the memory grown at once by about what
/// it takes. Made a piece at a time, a big map's copy (its thousands of buildings' and props'
/// pieces) grows the browser's memory in thousands of small steps, each a trip to the system:
/// 25 ms more on a 2000 x 1500 map. Already there (what undo let go): nothing grows.
fn make_room(map: &WorldMap) {
    let pieces = map.props.len() * (std::mem::size_of::<content::Placed>() + 32) + map.buildings.len() * 2048 + map.links.len() * 256;
    let mut room: Vec<u8> = vec![];
    // (no room: the copy finds what it can)
    let _ = room.try_reserve_exact(map.width * map.height * 5 + pieces);
    std::hint::black_box(&room);
}

const TEMP: Color32 = Color32::from_rgb(240, 170, 60);
const OWN: Color32 = Color32::from_rgb(110, 210, 130);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Tool {
    Select,
    Ground,
    Place,
    Trees,
    Build,
    Zones,
    Events,
    Dig,
    Strokes,
    Effects,
}

/// The digit keys and the tools they pick: Build has two, 5 and 9 (where the Blocks tool was).
const DIGITS: [(egui::Key, Tool); 10] = [
    (egui::Key::Num1, Tool::Select),
    (egui::Key::Num2, Tool::Ground),
    (egui::Key::Num3, Tool::Place),
    (egui::Key::Num4, Tool::Trees),
    (egui::Key::Num5, Tool::Build),
    (egui::Key::Num6, Tool::Zones),
    (egui::Key::Num7, Tool::Events),
    (egui::Key::Num8, Tool::Dig),
    (egui::Key::Num9, Tool::Build),
    (egui::Key::Num0, Tool::Strokes),
];

impl Tool {
    const ALL: [(Tool, &'static str, &'static str); 10] = [
        (Tool::Select, "Select", "Pick a prop to move (drag), turn (Q/E), scale or delete it."),
        (Tool::Ground, "Ground", "Paint terrain; the borders draw themselves. With \"set the level\", painted cells rise or sink to the level you chose."),
        (Tool::Place, "Place", "Put a prop from the database at the chosen level. Shift: off the grid."),
        (Tool::Trees, "Trees", "Paint tree areas: hard edges the player can't cross, filled with trees from a few settings."),
        (Tool::Build, "Build", "Build with blocks: Walls puts one against the face under the pointer; drag on the ground for a footprint, up from a top to raise it, from a side for a run. Erase takes them out. As you let go, the pieces round them (walls, corners, roofs, stairs) are laid from the kit. Esc: back to Select. An old-style building: its section in the panel, or Select's Edit."),
        (Tool::Zones, "Zones", "Paint the areas creatures roam, say who lives there by time of day, and drag links from treelines to zones."),
        (Tool::Events, "Events", "Put actors on the map (people, creatures, things with ways of their own) and events on cells, each with a script: dialog, choices, moves, the camera, sounds, flags, warps, battles."),
        (Tool::Dig, "Dig", "Take out the block of ground under the pointer: a top lowers the cell a level, a cliff face or a hollow's wall opens a hollow. Drag: one block from each cell crossed."),
        (Tool::Strokes, "Strokes", "Draw paths, rivers, walls and fences as lines of points snapped to the cells; edit or delete them. The ground and the pieces round each change are laid again."),
        (Tool::Effects, "Effects", "Put particle systems on the map: click for a point system, drag a rect for an area one; pick, move, resize or delete them, and set their parameters. No key: click it."),
    ];

    fn key(self) -> &'static str {
        match self {
            Tool::Select => "select",
            Tool::Ground => "ground",
            Tool::Place => "place",
            Tool::Trees => "trees",
            Tool::Build => "build",
            Tool::Zones => "zones",
            Tool::Events => "events",
            Tool::Dig => "dig",
            Tool::Strokes => "strokes",
            Tool::Effects => "effects",
        }
    }
}

struct Camera {
    target: Vec3,
    /// degrees; 0 looks north (the camera south of what it looks at)
    yaw: f32,
    /// degrees above the ground
    pitch: f32,
    distance: f32,
    /// closer for a while (inside a building): times the distance
    zoom: f32,
}

impl Camera {
    fn eye(&self) -> Vec3 {
        let (y, p) = (self.yaw.to_radians(), self.pitch.to_radians());
        self.target + Vec3::new(y.sin() * p.cos(), p.sin(), y.cos() * p.cos()) * self.distance * self.zoom
    }

    fn view_proj(&self, aspect: f32) -> Mat4 {
        let view = Mat4::look_at_rh(self.eye(), self.target, Vec3::Y);
        Mat4::perspective_rh(30f32.to_radians(), aspect.max(0.1), 0.1, 600.0) * view
    }

    /// Along the ground: right and forward (away from the camera).
    fn ground_axes(&self) -> (Vec3, Vec3) {
        let y = self.yaw.to_radians();
        (Vec3::new(y.cos(), 0.0, -y.sin()), Vec3::new(-y.sin(), 0.0, -y.cos()))
    }
}

/// Fit and Home: the camera's height and distance over a map `w` by `h` cells, seen from the
/// level it works on (`base`, world units) with what stands highest at `top`. A map whose top
/// the view of its width already shows is seen from its level as ever; a taller one (a tower
/// on a hill near the world's top) from half way up, far enough back that its top is in
/// sight too (from 52 degrees up, the view's top edge passes a third of the distance over
/// the target).
fn fit_view(w: f32, h: f32, base: f32, top: f32) -> (f32, f32) {
    let span = (top - base).max(0.0);
    let across = (w.max(h * 1.4) * 1.25).clamp(12.0, 160.0);
    if span * 3.2 <= across {
        return (base, across);
    }
    (base + span / 2.0, across.max(span * 1.8).min(220.0))
}

struct NewMap {
    id: String,
    name: String,
    width: u16,
    height: u16,
    terrain: String,
    /// stored as chunk files
    chunked: bool,
}

/// A chunked map being opened: its chunk files are on their way.
struct Loading {
    record: content::Map,
    space: Space,
    paths: Vec<String>,
}

pub struct MapEditor {
    content: Arc<Content>,
    level_height: f32,
    /// the highest level ground can be at (the world's, no higher than a map's rows can write)
    max_level: content::Level,
    /// the lowest level ground can be at (the world's)
    min_level: content::Level,
    map: WorldMap,
    /// where the map came from (a new one is the game's own)
    space: Space,
    dirty: bool,
    cam: Camera,
    /// the time of day the map is lit at, in hours (the editor's slider; the game's clock)
    hours: f32,
    grid: bool,
    /// the lamps lit whatever the time (a preview)
    lamps: bool,
    tool: Tool,
    /// the level tools work on
    level: content::Level,
    /// a touchpad's Ctrl+wheel points not yet a level step (`wheel_level`)
    wheel_rest: f32,
    /// 0: one cell, 1: 3x3, 2: 5x5...
    brush: i32,
    terrain: String,
    set_level: bool,
    /// the Ground brush makes the Abyss of what it paints (reserved: a hole with no floor,
    /// never reached on foot), whatever the level picked
    abyss: bool,
    /// the Ground tool's ramps
    ramp: ramps::RampTool,
    /// the Ground tool's Floors tab: flooring out of doors
    floorer: floors::Floorer,
    /// the Ground tool's Jumps tab: jumps between two cells, over the one between
    jump: jumps::JumpTool,
    /// the Dig tool: the block under the pointer and its stroke
    dig: dig::DigTool,
    /// the Build tool's blocks: the place picked (Walls, Erase…) and Pin, the face under the pointer, the pieces marked unsolved
    blocks: blocks::BlockTool,
    /// the Strokes tool: the stroke being drawn or picked, and the cells marked unsolved
    strokes: strokes::StrokeTool,
    /// the Effects tool: the system a click puts, the entry picked and its drag
    vfx_place: vfx_place::VfxPlace,
    /// what the solves said, the layers switched off (the editor's, not saved)
    solve: solve::Solve,
    /// where new games start, being picked on the map (the map panel's New game)
    start_pick: welcome::StartPick,
    /// signed in with GitHub, and what's published as a pull request (the top bar's Publish)
    publisher: publish::Publisher,
    /// the Review window; the pull request under review (this editor on its content); the one
    /// chosen to open (the app opens it: `take_review`); leaving a review
    reviewer: review::Reviewer,
    review: Option<Arc<review::Opened>>,
    review_enter: Option<Box<review::Opened>>,
    review_leave: bool,
    /// the content as last saved (noted collection by collection as it's written), and the
    /// editor's own edits since, told as a review is (marked wherever they show), looked for
    /// now and then while something's unsaved
    saved: Arc<Content>,
    edits: Option<Arc<content::diff::Review>>,
    edits_at: f64,
    /// signed in to Claude, for the model requests (the top bar's Claude sign-in)
    claude: claude::Claude,
    /// saving by itself (the top bar's Auto-save), and "Saved in this browser" (the Menu's, in
    /// the browser)
    autosave: saving::Autosave,
    kept_window: saving::KeptWindow,
    /// the top bar's Water (kept between runs) and how much of the water is drawn now
    water: underwater::WaterView,
    /// the terrains changed here (what grows through them: `growth.rs`; made, duplicated or
    /// edited: `terrains.rs`), to save
    terrains_dirty: std::collections::BTreeSet<String>,
    /// the Terrain window (the Ground tool's Edit…)
    terrain_window: terrains::TerrainWindow,
    prop: Option<String>,
    turn: f32,
    prop_filter: String,
    selected: Option<usize>,
    area: Option<usize>,
    remove_cells: bool,
    /// under the pointer: on the chosen level's plane, and on the ground itself
    plane_hit: Option<Vec3>,
    ground_hit: Option<(i32, i32)>,
    /// moving a prop: where it was grabbed, from its centre
    grab: Option<Vec2>,
    /// moving a building: where it was grabbed, from its corner
    building_grab: Option<Vec2>,
    /// Tweak (the selected prop's panel): a drag moves it within its cells, not to others
    tweak: bool,
    stroke: bool,
    stroke_ground: bool,
    /// the last cell a stroke painted (strokes fill the cells between two frames)
    last_cell: Option<(i32, i32)>,
    undo: Vec<WorldMap>,
    redo: Vec<WorldMap>,
    need_ground: bool,
    need_cells: bool,
    need_props: bool,
    need_trees: bool,
    need_buildings: bool,
    /// the open map on the GPU, square by square
    gpu: stream::GpuState,
    /// the lights and the sounds of the map's props and buildings, kept until they change
    /// (a big map has thousands)
    placed_lights: Option<Vec<world::lights::PlacedLight>>,
    placed_sounds: Option<Vec<world::sounds::PlacedSound>>,
    /// the `along` hook (what lies along ramps), kept like them
    along_hook: Option<String>,
    /// the maps around it in its world, drawn where they lie
    around: around::Around,
    /// the rigged models whose moving parts are on the GPU
    skinned_sent: std::collections::HashSet<String>,
    /// a chunked map whose chunk files are on their way
    loading: Option<Loading>,
    /// the World view
    worlds: worlds::Worlds,
    /// a walker coming from the map next to this one: where it stands once the map is up
    arrive: Option<((i32, i32), f32)>,
    /// props' real models, loaded (by prop id), and the ones that wouldn't load
    models: world::mesh::Models,
    /// each loaded model's generation, one more each time its file is read: what was built
    /// with another (a square built before the file came) is built again
    model_versions: std::collections::HashMap<String, u64>,
    model_failed: std::collections::HashSet<String>,
    /// the grass props' models in levels for their copies (`world::grass`), kept while they
    /// stay as they were
    grass_levels: std::cell::RefCell<world::grass::Cache>,
    /// the building being drawn or designed
    draft: Option<build::Draft>,
    selected_building: Option<usize>,
    /// the cells lit while a building is designed, as last sent to the GPU
    focus_sent: Option<Vec<(i32, i32)>>,
    /// the asset browser
    assets: assets::Assets,
    /// pictures for Claude to model in Blender
    requests: requests::Requests,
    /// the Builds panel: the game built into a folder
    builds: builds::Builds,
    /// the JSON panel: the map's files as Save writes them
    json: json::Json,
    /// the Visual effects panel: a particle system or a shared emitter as a graph, or its JSON
    vfx_edit: vfx_edit::VfxEdits,
    /// the visual effects changed in their panel and not saved yet: ("vfx" or "emitters", id)
    vfx_dirty: std::collections::BTreeSet<(&'static str, String)>,
    /// the welcome (what the editor is, how to add to the game) on top of everything
    pub welcome: bool,
    /// its "Don't show this again"
    welcome_hide: bool,
    /// behind the main menu: when its camera began drifting
    backdrop_t0: Option<f64>,
    /// a world point the checks want on the screen (`point:x,y,z`)
    probe: Option<Vec3>,
    walker: Option<walk::Walker>,
    /// the grass gives way under whoever walks through it (off for the checks: `trample:off`)
    pub trample: bool,
    /// a building's upper part fading as the walker goes in or out
    fade: Option<walk::Fade>,
    /// the sides of a building whose walls face the camera: cut down to a stub while the
    /// walker is inside (they'd hide the room)
    front: world::buildings::Sides,
    /// walls cut down, or rising back, as the camera turned: fading
    wall_fade: Option<walk::WallFade>,
    /// which cells block on foot (until the map changes)
    blocked: Option<Vec<bool>>,
    /// which cells can be swum in (cleared with `blocked`)
    swimmable: Option<Vec<bool>>,
    /// what a swimmer at the surface bobs by: the water as its shader reads it (cleared with
    /// `swimmable`)
    sea_field: Option<walk::SeaCache>,
    /// the sea's waves as the renderer draws them (the app's `waves` hook, set each frame): a
    /// swimmer bobs only where they move the surface (4)
    pub waves: u8,
    /// the effects' lights this frame (their `light` renderers'), and how many of them are
    /// drawn at most (the Options' Particles, set each frame), on top of the lamps
    pub vfx_lights: Vec<render::scene::SpotLight>,
    pub particle_lights: usize,
    /// the Options' particles scale (0.25, 0.5, 1), set each frame; the particle systems
    /// playing on the map (made from the content when the first is spawned: `vfx.rs`), how
    /// many were spawned (each one's seed), and the pictures of theirs that couldn't be read
    pub particles: f32,
    /// whether the renderer simulates particles on the GPU (set each frame), and who says which
    /// emitters go there as the systems are made (`vfx_draw::place_on_gpu`)
    pub particles_gpu: bool,
    vfx_resolver: render::particles_gpu::Resolver,
    systems: Option<world::vfx_sim::Effects>,
    vfx_spawned: u64,
    /// the systems the map and its props play of themselves, where they stand, and their keys
    /// among `systems`, one a place (none: its play was refused); worked out again when
    /// `placed_vfx_stale` (as the lamps are)
    placed_vfx: (Vec<world::vfx_places::PlacedVfx>, Vec<Option<u64>>),
    placed_vfx_stale: bool,
    vfx_failed: std::collections::BTreeSet<String>,
    /// the moving things' mesh must be sent again
    extra_changed: bool,
    files: crate::platform::Files,
    zone_sel: Option<usize>,
    /// the underwater pool picked in the Zones tool
    water_sel: Option<usize>,
    /// the Zones tool links treelines (else it paints zones)
    linking: bool,
    link_drag: Option<Vec<(i32, i32)>>,
    hover_treeline: Vec<(i32, i32)>,
    zones_changed: bool,
    spawner: world::spawn::Spawner,
    /// where whoever tramples the grass has just been (the grass springing back behind them)
    trails: trample::Trails,
    /// the story's Bag (the overworld's: the HUD opens it, battles take from it)
    pub bag: crate::bag::Bag,
    /// who lives in the zones (the map's spawns record)
    spawns: content::Spawns,
    creatures_on: bool,
    debug: bool,
    /// creature pictures: loaded (size) or missing
    sprites: std::collections::HashMap<String, Option<(u32, u32)>>,
    sprites_wanted: Vec<String>,
    last_tick: f64,
    pool_period: String,
    creature_filter: String,
    last_ray: Option<(Vec3, Vec3)>,
    status: String,
    new_map: Option<NewMap>,
    width_edit: u16,
    height_edit: u16,
    view_proj: Mat4,
    viewport: egui::Rect,
    /// the actors alive on the map
    live: Vec<actors::Live>,
    /// the story: a running script, the flags, the dialog
    story: events::Story,
    /// the Events tool's state
    evt: events::Panel,
    sounds_on: bool,
    animate: bool,
    /// rigged props posed this frame
    animated_n: usize,
    /// this frame's time, for the scripts' host
    now: f64,
    /// templates: capturing one, the list, what's dragged over the map
    tpl: templates::Templates,
    /// the Post-processing window (the toon look)
    post: post::Post,
    /// the Abilities window
    abilities: abilities::Abilities,
    /// the Timeline panel: an ability playing out on the map
    tl: timeline::Timelines,
    /// the game's overworld: the map walked, no editing (`play_ui`)
    play: bool,
    /// the game's screens: the old handhelds' pixels and colours (the Options'), the frosted
    /// copy of the picture for the HUD's glass
    pub retro: render::scene::Retro,
    pub frost: bool,
    /// the story's team: who fought in the last battles, the main
    pub team: crate::team::TeamLog,
    /// the HUD has the game's buttons (its ring, a window of its): no walking, no talking
    pub hud_busy: bool,
    /// someone in the party can dive (set by the game each frame): the walker swims onto water
    /// and dives under it
    pub can_dive: bool,
    /// the panels' layout: each docked or floating, open or closed (kept between runs)
    dock: dock::Dock,
}

pub(crate) fn gpu(v: &[mesh::Vertex]) -> Vec<MapVertex> {
    v.iter().map(|v| MapVertex { pos: v.pos, normal: v.normal, uv: v.uv, color: v.color, toon: v.toon, wind: v.wind }).collect()
}

fn hex(c: &str) -> Color32 {
    let v = u32::from_str_radix(c.trim_start_matches('#'), 16).unwrap_or(0xff00ff);
    Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}

/// Where a widget is, for the checks (`<body data-ui-...>`, "x,y" in CSS pixels).
fn mark(name: &str, r: &egui::Response) {
    let c = r.rect.center();
    crate::platform::set_hook(name, &format!("{:.0},{:.0}", c.x, c.y));
}

// The panels' look, shared by every tool: sections, hints, warnings, swatches, tags and
// pickers, so the editor reads the same everywhere.

/// A section's title in a panel.
fn section(ui: &mut egui::Ui, text: &str) {
    ui.add_space(8.0);
    ui.label(section_title(text));
    ui.add_space(2.0);
}

/// A section's title with a mark by it when the pull request under review changed what's in
/// it (`changed`: how, and what).
fn section_with(ui: &mut egui::Ui, text: &str, changed: Option<(content::diff::Kind, String)>) {
    ui.add_space(8.0);
    ui.horizontal(|ui| {
        ui.label(section_title(text));
        if let Some((kind, about)) = changed {
            review::dot(ui, kind, &about);
        }
    });
    ui.add_space(2.0);
}

fn section_title(text: &str) -> RichText {
    RichText::new(text.to_uppercase()).font(crate::title::menu_font(10.5)).color(Color32::from_gray(160))
}

/// A section that folds: its title as `section`'s, an arrow before it, the whole row clicked to
/// fold what's under it or open it again (open until folded: egui's memory keeps it). Whether
/// it's open (the caller draws what's under it then); marked `uiSection_<title>`.
fn fold_section(ui: &mut egui::Ui, text: &str) -> bool {
    fold_section_with(ui, text, |_| {})
}

/// A section that folds (`fold_section`), `beside` drawing next to its title (a button there
/// takes its own clicks).
fn fold_section_with(ui: &mut egui::Ui, text: &str, beside: impl FnOnce(&mut egui::Ui)) -> bool {
    ui.add_space(6.0);
    let (open, r) = fold_row(ui, egui::Id::new(("panel section", text)), true, |ui| {
        ui.add(egui::Label::new(section_title(text)).selectable(false));
        beside(ui);
    });
    mark(&format!("uiSection_{}", text.replace(' ', "")), &r);
    open
}

/// How wide the arrow of something that folds is, with its room.
const ARROW: f32 = 14.0;

/// How tall a row of a list is (a terrain, a folding header).
const ROW: f32 = 20.0;

/// The header of something that folds: an arrow, then what `add` draws, the whole row (as wide
/// as there's room) clicked to fold it or open it (`open` until then). Whether it's open, and
/// the row.
fn fold_row(ui: &mut egui::Ui, id: egui::Id, open: bool, add: impl FnOnce(&mut egui::Ui)) -> (bool, egui::Response) {
    let mut state = egui::collapsing_header::CollapsingState::load_with_default_open(ui.ctx(), id, open);
    // the row first: what's drawn in it comes after, so a button there takes its own clicks
    let (_, rect) = ui.allocate_space(egui::vec2(ui.available_width(), ROW));
    let r = ui.interact(rect, id.with("row"), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
    if r.clicked() {
        state.toggle(ui);
    }
    let mut inside = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::left_to_right(egui::Align::Center)));
    let (at, _) = inside.allocate_exact_size(egui::vec2(ARROW - inside.spacing().item_spacing.x, 12.0), Sense::hover());
    add(&mut inside);
    let color = if r.contains_pointer() { Color32::from_gray(220) } else { Color32::from_gray(160) };
    arrow(ui, at, state.openness(ui.ctx()), color);
    state.store(ui.ctx());
    (state.is_open(), r)
}

/// A row's icon button (Duplicate, Edit): dim until its row is picked or under the pointer
/// (`lit`), marked `name`.
fn row_icon(ui: &mut egui::Ui, icon: egui::ImageSource<'static>, lit: bool, tip: &str, name: &str) -> egui::Response {
    let tint = if lit { ui.visuals().text_color() } else { Color32::from_gray(105) };
    let image = egui::Image::new(icon).fit_to_exact_size(egui::vec2(14.0, 14.0)).tint(tint);
    let r = ui.add(egui::Button::image(image).frame(false)).on_hover_text(tip);
    mark(name, &r);
    r
}

/// The arrow of something that folds, in `rect`: pointing right when it's shut, down when it's
/// open (`openness` between).
fn arrow(ui: &egui::Ui, rect: egui::Rect, openness: f32, color: Color32) {
    let r = egui::Rect::from_center_size(rect.center(), egui::vec2(8.0, 8.0));
    let turn = egui::emath::Rot2::from_angle(egui::emath::remap(openness, 0.0..=1.0, -std::f32::consts::FRAC_PI_2..=0.0));
    let points = [r.left_top(), r.right_top(), r.center_bottom()].map(|p| r.center() + turn * (p - r.center()));
    ui.painter().add(egui::Shape::convex_polygon(points.to_vec(), color, egui::Stroke::NONE));
}

/// The edge of the panels' boxes and cards.
const EDGE: Color32 = Color32::from_gray(64);

/// A box of controls that go together, bordered, its title set into its top edge (as a form's
/// fieldset), as wide as there's room. What `add` returns.
fn fieldset<R>(ui: &mut egui::Ui, title: &str, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    fieldset_with(ui, title, None, add)
}

/// A fieldset with a mark by its title (`changed`: how what's in it changed in the pull request
/// under review, and what; the mark says it when hovered).
fn fieldset_with<R>(ui: &mut egui::Ui, title: &str, changed: Option<(content::diff::Kind, String)>, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let galley = egui::WidgetText::from(RichText::new(title).size(11.0)).into_galley(ui, Some(egui::TextWrapMode::Extend), f32::INFINITY, egui::TextStyle::Body);
    let half = (galley.size().y / 2.0).round();
    let dot = if changed.is_some() { 12.0 } else { 0.0 };
    ui.add_space(half);
    let r = egui::Frame::new().inner_margin(egui::Margin { left: 8, right: 8, top: half as i8 + 3, bottom: 6 }).show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        add(ui)
    });
    let rect = r.response.rect.shrink(0.5);
    let at = egui::pos2(rect.left() + 9.0, rect.top() - half);
    ui.painter().add(egui::Shape::line(open_outline(rect, 5.0, (at.x - 4.0, at.x + galley.size().x + dot + 4.0)), egui::Stroke::new(1.0, EDGE)));
    let wide = galley.size().x;
    ui.painter().galley(at, galley, Color32::from_gray(175));
    if let Some((kind, about)) = changed {
        let centre = egui::pos2(at.x + wide + 6.0, rect.top());
        ui.painter().circle_filled(centre, 3.5, review::colour(kind));
        ui.interact(egui::Rect::from_center_size(centre, egui::vec2(12.0, 12.0)), egui::Id::new(("fieldset mark", title, rect.min.y as i32)), Sense::hover()).on_hover_text(about);
    }
    ui.add_space(2.0);
    r.inner
}

/// A rounded rectangle's outline, left open along its top edge from `gap.0` to `gap.1` (for a
/// title): from the gap's right end round to its left.
fn open_outline(rect: egui::Rect, radius: f32, gap: (f32, f32)) -> Vec<egui::Pos2> {
    let r = radius.min(rect.width() / 2.0).min(rect.height() / 2.0);
    let mut out = vec![egui::pos2(gap.1, rect.top())];
    // the corners clockwise (on the screen), each a quarter turn from where it starts
    let corners = [(rect.right() - r, rect.top() + r, -0.25), (rect.right() - r, rect.bottom() - r, 0.0), (rect.left() + r, rect.bottom() - r, 0.25), (rect.left() + r, rect.top() + r, 0.5)];
    for (x, y, from) in corners {
        for k in 0..=6 {
            let a = (from + k as f32 / 24.0) * std::f32::consts::TAU;
            out.push(egui::pos2(x + r * a.cos(), y + r * a.sin()));
        }
    }
    out.push(egui::pos2(gap.0, rect.top()));
    out
}

/// A form's rows in a fieldset: each a label, then its control (`ui.end_row()` after each), the
/// sliders as wide as the rest of the row leaves.
fn form(ui: &mut egui::Ui, id: impl egui::AsIdSalt, add: impl FnOnce(&mut egui::Ui)) {
    ui.spacing_mut().slider_width = (ui.available_width() - 136.0).clamp(48.0, 180.0);
    egui::Grid::new(id).num_columns(2).spacing([8.0, 4.0]).show(ui, add);
}

/// One of a list (a meadow's plants, a look's layers) as a card: a bordered box whose header
/// folds what's under it (shut until opened), lined up with the other cards': its arrow, what
/// `left` draws and its name from the left (the name clicked folds it too), what `right` draws
/// from the right edge in (the rightmost first). `it` goes to each in turn; its arrow marked
/// `key`. What `right` returns.
#[allow(clippy::too_many_arguments)]
fn card<T, R>(
    ui: &mut egui::Ui,
    id: egui::Id,
    key: &str,
    name: &str,
    it: &mut T,
    left: impl FnOnce(&mut egui::Ui, &mut T),
    right: impl FnOnce(&mut egui::Ui, &mut T) -> R,
    body: impl FnOnce(&mut egui::Ui, &mut T),
) -> R {
    let (out, named) = egui::Frame::new()
        .stroke(egui::Stroke::new(1.0, EDGE))
        .corner_radius(5.0)
        .inner_margin(egui::Margin { left: 4, right: 4, top: 2, bottom: 2 })
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            let state = egui::collapsing_header::CollapsingState::load_with_default_open(ui.ctx(), id, false);
            let header = state.show_header(ui, |ui| {
                left(ui, it);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let out = right(ui, it);
                    let named = ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| ui.add(egui::Label::new(name).truncate().selectable(false).sense(Sense::click()))).inner;
                    (out, named.clicked())
                })
                .inner
            });
            let (arrow, head, _) = header.body_unindented(|ui| {
                ui.add_space(2.0);
                body(ui, it);
                ui.add_space(2.0);
            });
            mark(key, &arrow);
            head.inner
        })
        .inner;
    if named {
        let mut state = egui::collapsing_header::CollapsingState::load_with_default_open(ui.ctx(), id, false);
        state.toggle(ui);
        state.store(ui.ctx());
    }
    ui.add_space(3.0);
    out
}

/// What a sign button shows.
#[derive(Clone, Copy)]
enum Sign {
    /// a cross: take it off
    Cross,
    /// an arrow up: move it up
    Up,
}

/// A small button with a sign drawn on it (the fonts have no ✕ or ↑).
fn sign_button(ui: &mut egui::Ui, sign: Sign, enabled: bool) -> egui::Response {
    let r = ui.add_enabled(enabled, egui::Button::new("").small().min_size(egui::vec2(18.0, 18.0)));
    let color = if !enabled {
        Color32::from_gray(90)
    } else if r.hovered() {
        Color32::from_gray(235)
    } else {
        Color32::from_gray(180)
    };
    let (m, d, stroke) = (r.rect.center(), 3.5, egui::Stroke::new(1.5, color));
    let p = |x: f32, y: f32| m + egui::vec2(x, y);
    match sign {
        Sign::Cross => {
            ui.painter().line_segment([p(-d, -d), p(d, d)], stroke);
            ui.painter().line_segment([p(-d, d), p(d, -d)], stroke);
        }
        Sign::Up => {
            ui.painter().add(egui::Shape::line(vec![p(-d, 2.0), p(0.0, -2.5), p(d, 2.0)], stroke));
        }
    }
    r
}

/// A rule across the panel, a few words in its middle: what's under it goes with what's above.
fn divider(ui: &mut egui::Ui, text: &str) {
    ui.add_space(10.0);
    let galley = egui::WidgetText::from(RichText::new(text).size(11.0)).into_galley(ui, Some(egui::TextWrapMode::Extend), f32::INFINITY, egui::TextStyle::Body);
    let (rect, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), galley.size().y), Sense::hover());
    let (mid, half) = (rect.center(), galley.size().x / 2.0);
    let stroke = egui::Stroke::new(1.0, Color32::from_gray(78));
    ui.painter().hline(rect.left()..=mid.x - half - 6.0, mid.y.round() + 0.5, stroke);
    ui.painter().hline(mid.x + half + 6.0..=rect.right(), mid.y.round() + 0.5, stroke);
    ui.painter().galley(egui::pos2(mid.x - half, rect.top()), galley, Color32::from_gray(165));
    ui.add_space(2.0);
}

/// How much taller a group of the top bar is than its buttons: its border and its margin.
const GROUP_EDGE: f32 = 4.0;

/// Where the top bar's first row is, and how much of its width the panels' toggles take
/// (memory's key: `group` leaves it them).
const TOP_ROW: &str = "top bar's first row";

/// A group of the top bar: those of a kind together, side by side in a border of their own,
/// marked `name` (for the checks: where it is). In a row that wraps, a whole group goes on to
/// the next when it no longer fits (its width as the frame before had it: a group's size isn't
/// known before it's drawn, so the row couldn't wrap it by itself).
fn group<R>(ui: &mut egui::Ui, name: &str, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let id = egui::Id::new(("top-bar group", name));
    let wide = ui.ctx().data(|d| d.get_temp::<f32>(id));
    // what this row leaves (the first, less what the panels' toggles take)
    let taken = ui.ctx().data(|d| d.get_temp::<(f32, f32)>(egui::Id::new(TOP_ROW))).filter(|(top, _)| ui.cursor().top() <= top + 1.0).map(|(_, w)| w).unwrap_or(0.0);
    if ui.layout().main_wrap && wide.is_some_and(|w| w > ui.available_size_before_wrap().x - taken) {
        ui.end_row();
    }
    let r = egui::Frame::new()
        .stroke(egui::Stroke::new(1.0, Color32::from_gray(64)))
        .corner_radius(5.0)
        .inner_margin(egui::Margin::symmetric(5, 1))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                add(ui)
            })
            .inner
        });
    mark(name, &r.response);
    ui.ctx().data_mut(|d| d.insert_temp(id, r.response.rect.width()));
    r.inner
}

/// A tool's tooltip: its digit keys ("5 or 9" for Build) and what it does; a tool with none (Effects): what it does.
fn tool_tip(tool: Tool, help: &str) -> String {
    let keys: Vec<&str> = DIGITS.iter().filter(|d| d.1 == tool).map(|d| d.0.name()).collect();
    if keys.is_empty() {
        help.to_string()
    } else {
        format!("{} · {help}", keys.join(" or "))
    }
}

/// A quiet line under a control: what it does, or a key (small, in italics).
fn hint(ui: &mut egui::Ui, text: &str) {
    ui.label(RichText::new(text).size(11.0).italics().color(Color32::from_gray(150)));
}

/// Levels below 0 (the ocean floor, under water), in blue; the Abyss, in red, wherever
/// they're named (its cells on the map show only as the shader's dark water).
const BELOW_0: Color32 = Color32::from_rgb(110, 160, 220);
const ABYSS_RED: Color32 = Color32::from_rgb(220, 120, 110);
const ABYSS_ABOUT: &str = "Reserved: the Abyss is a hole with no floor, kept for quests and zones to come. Nothing stands on it and no one walks onto it.";

/// A level as the editor names it, and its colour (None: the usual text's).
fn level_text(l: content::Level) -> (String, Option<Color32>) {
    match l {
        content::ABYSS => ("the Abyss".to_string(), Some(ABYSS_RED)),
        l if l < 0 => (format!("level {l}"), Some(BELOW_0)),
        l => (format!("level {l}"), None),
    }
}

/// The elevation field's two sliders for a level, below 0 and above it: the value each shows
/// and whether it's the one in use. The one on the other side of 0 (both, at 0) rests at its
/// inner end, -1 or +1.
fn level_sliders(level: content::Level) -> [(content::Level, bool); 2] {
    [if level < 0 { (level, true) } else { (-1, false) }, if level > 0 { (level, true) } else { (1, false) }]
}

/// The width of the elevation field without its sliders (the arrows, the level, the Abyss and
/// the spaces), before the first frame measures it.
const LEVEL_FIELD_FIXED: f32 = 140.0;

/// The elevation field's sliders: 56 wide, or the room the rest of the row leaves shared
/// between them, never under 16.
fn level_slider_width(room: f32, fixed: f32, sliders: usize) -> f32 {
    if sliders == 0 {
        return 56.0;
    }
    ((room - fixed) / sliders as f32).clamp(16.0, 56.0)
}

/// One of the elevation field's sliders (none for an empty range: a world with nothing below
/// or above 0), greyed when not in use: the level it was dragged to.
fn level_slider(ui: &mut egui::Ui, (mut v, active): (content::Level, bool), range: std::ops::RangeInclusive<content::Level>, about: &str, name: &str) -> Option<content::Level> {
    if range.is_empty() {
        return None;
    }
    ui.scope(|ui| {
        if !active {
            ui.multiply_opacity(0.4);
        }
        let r = ui.add(egui::Slider::new(&mut v, range).show_value(false)).on_hover_text(about);
        mark(name, &r);
        r.changed().then_some(v)
    })
    .inner
}

/// A map's lowest ground (0 at most), where the Abyss, which has no floor, is picked and
/// marked.
fn lowest_floor(map: &WorldMap) -> content::Level {
    map.level.iter().copied().filter(|&l| l != content::ABYSS).min().unwrap_or(0).min(0)
}

/// Something that needs attention (as a hint, in orange).
fn warn(ui: &mut egui::Ui, text: &str) {
    ui.label(RichText::new(text).size(11.0).italics().color(Color32::from_rgb(255, 170, 90)));
}

/// How wide a square of colour is.
const SWATCH: f32 = 14.0;

/// A square of colour.
fn swatch(ui: &mut egui::Ui, color: &str) {
    let (r, _) = ui.allocate_exact_size(egui::vec2(SWATCH, SWATCH), Sense::hover());
    ui.painter().rect_filled(r, 3.0, hex(color));
}

/// The space a record lives in, as a tag.
fn badge(ui: &mut egui::Ui, space: Space) {
    let (text, color) = match space {
        Space::Temporary => ("TEMPORARY", TEMP),
        Space::Content => ("GAME", OWN),
    };
    ui.label(RichText::new(text).size(9.5).strong().color(Color32::BLACK).background_color(color));
}

/// A drop-down of (id, name, colour) choices, the chosen one's swatch next to it; true when
/// the choice changed.
fn pick(ui: &mut egui::Ui, salt: &str, current: &mut String, choices: &[(String, String, String)]) -> bool {
    let chosen = choices.iter().find(|(id, _, _)| id == current);
    let shown = chosen.map(|(_, n, _)| n.clone()).unwrap_or_else(|| if current.is_empty() { "none".to_string() } else { current.clone() });
    let color = chosen.map(|(_, _, c)| c.clone());
    let mut changed = false;
    ui.horizontal(|ui| {
        if let Some(c) = &color {
            swatch(ui, c);
        }
        egui::ComboBox::from_id_salt(salt).selected_text(shown).width(150.0).show_ui(ui, |ui| {
            for (id, name, c) in choices {
                ui.horizontal(|ui| {
                    swatch(ui, c);
                    changed |= ui.selectable_value(current, id.clone(), name).changed();
                });
            }
        });
    });
    changed
}

fn slug_ok(id: &str) -> bool {
    !id.is_empty() && id.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '-')
}

const AREA_COLORS: [[f32; 4]; 6] = [
    [0.15, 0.55, 0.2, 0.35],
    [0.2, 0.4, 0.75, 0.35],
    [0.75, 0.45, 0.15, 0.35],
    [0.6, 0.2, 0.6, 0.35],
    [0.2, 0.65, 0.65, 0.35],
    [0.7, 0.7, 0.2, 0.35],
];

impl MapEditor {
    /// The editor on a pull request's content, to review it: `base` (the game as the app has
    /// it) with the pull request's files laid over, in files of its own (the app's `base_path`),
    /// the first map it changes open (else the one games start on). Nothing it does is saved or
    /// kept; the app parks the user's own editor meanwhile.
    pub fn new_review(base: Arc<Content>, opened: Box<review::Opened>, base_path: &str) -> MapEditor {
        let files = crate::platform::Files::new(base_path);
        let content = Arc::new(review::overlay(&base, &opened, &files));
        let first = opened.review.records_of("maps").into_iter().map(|(id, _)| id).find(|id| content.maps.contains(id));
        let start = content.world().start.map;
        let open = first.or_else(|| (!start.is_empty()).then_some(start));
        let number = opened.pull.number;
        let mut ed = MapEditor::new(content, open.as_deref(), files);
        ed.review = Some(Arc::new(*opened));
        ed.status = format!("Reviewing #{number}: read-only, every change marked");
        ed
    }

    pub fn new(content: Arc<Content>, open: Option<&str>, files: crate::platform::Files) -> MapEditor {
        let world = content.world();
        let entry = open.and_then(|id| content.maps.entry(id)).or_else(|| content.maps.entries().first());
        let (map, space) = match entry {
            Some(e) => (WorldMap::from_record(&e.value), e.space),
            None => (WorldMap::new("new_map", "New map", 32, 24, Self::first_terrain(&content).as_str()), Space::Content),
        };
        let terrain = Self::first_terrain(&content);
        let prop = content.props.iter().next().map(|p| p.id.clone());
        // a chunked map's cells come from its files: opened once the editor stands
        let chunked = entry.filter(|e| e.value.chunked()).map(|e| e.value.id.clone());
        let mut ed = MapEditor {
            level_height: world.level_height() as f32,
            max_level: world.max_level.min(content::LEVEL_TOP as u8) as content::Level,
            min_level: world.min_level,
            cam: Camera { target: Vec3::ZERO, yaw: 0.0, pitch: 52.0, distance: 40.0, zoom: 1.0 },
            hours: 12.0,
            grid: true,
            lamps: false,
            tool: Tool::Ground,
            level: 0,
            wheel_rest: 0.0,
            brush: 0,
            terrain,
            set_level: true,
            abyss: false,
            ramp: ramps::RampTool::default(),
            floorer: floors::Floorer::default(),
            jump: jumps::JumpTool::default(),
            dig: dig::DigTool::default(),
            blocks: blocks::BlockTool::default(),
            strokes: strokes::StrokeTool::default(),
            vfx_place: vfx_place::VfxPlace::default(),
            solve: solve::Solve::default(),
            start_pick: Default::default(),
            publisher: Default::default(),
            reviewer: Default::default(),
            review: None,
            review_enter: None,
            review_leave: false,
            saved: content.clone(),
            edits: None,
            edits_at: 0.0,
            claude: Default::default(),
            autosave: Default::default(),
            kept_window: Default::default(),
            water: Default::default(),
            terrains_dirty: Default::default(),
            terrain_window: Default::default(),
            prop,
            turn: 0.0,
            prop_filter: String::new(),
            selected: None,
            area: None,
            remove_cells: false,
            plane_hit: None,
            ground_hit: None,
            grab: None,
            building_grab: None,
            tweak: false,
            stroke: false,
            stroke_ground: false,
            last_cell: None,
            undo: vec![],
            redo: vec![],
            need_ground: true,
            need_cells: false,
            need_props: true,
            need_trees: true,
            need_buildings: true,
            gpu: Default::default(),
            placed_lights: None,
            placed_sounds: None,
            along_hook: None,
            around: Default::default(),
            skinned_sent: Default::default(),
            loading: None,
            worlds: worlds::Worlds::default(),
            arrive: None,
            models: world::mesh::Models::new(),
            model_versions: Default::default(),
            model_failed: std::collections::HashSet::new(),
            grass_levels: Default::default(),
            draft: None,
            selected_building: None,
            focus_sent: None,
            assets: assets::Assets::default(),
            requests: requests::Requests::default(),
            builds: Default::default(),
            json: Default::default(),
            vfx_edit: Default::default(),
            vfx_dirty: Default::default(),
            welcome: false,
            welcome_hide: false,
            backdrop_t0: None,
            probe: None,
            walker: None,
            trample: true,
            fade: None,
            front: Default::default(),
            wall_fade: None,
            blocked: None,
            swimmable: None,
            sea_field: None,
            waves: 4,
            vfx_lights: vec![],
            particle_lights: render::scene::Quality::default().particle_lights as usize,
            particles: render::scene::Quality::default().particles,
            particles_gpu: false,
            vfx_resolver: render::particles_gpu::Resolver::new(false),
            systems: None,
            vfx_spawned: 0,
            placed_vfx: (vec![], vec![]),
            placed_vfx_stale: true,
            vfx_failed: Default::default(),
            extra_changed: false,
            files,
            zone_sel: None,
            water_sel: None,
            linking: false,
            link_drag: None,
            hover_treeline: vec![],
            zones_changed: false,
            spawner: world::spawn::Spawner::new(7),
            trails: Default::default(),
            spawns: content::Spawns::default(),
            creatures_on: true,
            debug: false,
            sprites: std::collections::HashMap::new(),
            sprites_wanted: vec![],
            last_tick: 0.0,
            pool_period: "day".into(),
            creature_filter: String::new(),
            last_ray: None,
            status: String::new(),
            new_map: None,
            width_edit: map.width as u16,
            height_edit: map.height as u16,
            view_proj: Mat4::IDENTITY,
            viewport: egui::Rect::NOTHING,
            live: vec![],
            story: Default::default(),
            evt: Default::default(),
            sounds_on: true,
            animate: true,
            animated_n: 0,
            now: 0.0,
            tpl: Default::default(),
            post: Default::default(),
            abilities: Default::default(),
            tl: Default::default(),
            play: false,
            retro: Default::default(),
            frost: false,
            team: Default::default(),
            bag: Default::default(),
            hud_busy: false,
            can_dive: false,
            dock: dock::Dock::load(),
            dirty: false,
            space,
            map,
            content,
        };
        ed.map.know_doors(&ed.content);
        ed.load_spawns();
        ed.recentre();
        ed.open_as_laid_out();
        if let Some(id) = chunked {
            ed.open(&id);
        }
        ed
    }

    /// The game's overworld on a map: walking from where the save left off (on that map),
    /// else from the middle, with the story's flags.
    pub fn new_play(content: Arc<Content>, map: &str, files: crate::platform::Files, save: Option<&SaveGame>) -> MapEditor {
        let mut ed = MapEditor::new(content, Some(map), files);
        ed.play = true;
        ed.creatures_on = true;
        ed.grid = false;
        if let Some(s) = save {
            ed.story.flags = s.flags.clone();
            ed.team = s.team.clone();
            // (a story saved before there was a Bag starts with the usual few)
            ed.bag = if s.bag.pockets.is_empty() { crate::bag::Bag::starting(&ed.content) } else { s.bag.clone() };
            if s.map == ed.map.id && ed.map.index(s.at[0], s.at[1]).is_some() {
                ed.arrive = Some(((s.at[0], s.at[1]), s.facing as f32));
            }
        }
        if ed.loading.is_none() {
            // a map held as rows is up already: stand on it now
            ed.finish_arrival();
            if ed.walker.is_none() {
                ed.start_walk();
            }
            if let Some(s) = save.filter(|s| s.map == ed.map.id) {
                ed.set_walker_floor(s.floor);
            }
            ed.play_camera();
        }
        ed
    }

    pub fn playing(&self) -> bool {
        self.play
    }

    /// The open map's name.
    pub fn map_name(&self) -> &str {
        &self.map.name
    }

    /// A script or a dialog has the floor.
    pub fn story_busy(&self) -> bool {
        self.story.machine.is_some() || self.story.dialog.is_some()
    }

    /// The overworld's view: close, over the walker's shoulder.
    fn play_camera(&mut self) {
        self.cam.distance = PLAY_DISTANCE;
        self.cam.pitch = PLAY_PITCH;
        self.cam.yaw = 0.0;
        if let Some(w) = &self.walker {
            self.cam.target = w.pos(self.now);
        }
    }

    /// The story as it stands, to keep between runs.
    pub fn save_game(&self) -> SaveGame {
        let (at, facing) = match &self.walker {
            Some(w) => ([w.cell.0, w.cell.1], w.facing as f64),
            None => ([self.cam.target.x.floor() as i32, self.cam.target.z.floor() as i32], 0.0),
        };
        SaveGame { map: self.map.id.clone(), at, facing, floor: self.walker_floor(), flags: self.story.flags.clone(), team: self.team.clone(), bag: self.bag.clone() }
    }

    fn first_terrain(content: &Content) -> String {
        content.terrains.iter().next().map(|t| t.id.clone()).unwrap_or_else(|| "grass".into())
    }

    /// The content with what was saved here, for the rest of the game.
    pub fn content(&self) -> Arc<Content> {
        self.content.clone()
    }

    /// The Ground and Trees brushes' size (tests): "0" for one cell, up to "4" (9 x 9).
    pub fn set_brush(&mut self, arg: &str) {
        if let Ok(b) = arg.trim().parse::<i32>() {
            self.brush = b.clamp(0, 4);
        }
    }

    /// A world point whose place on the screen the checks read (`<body data-point>`).
    pub fn probe(&mut self, args: &str) {
        let v: Vec<f32> = args.split(',').filter_map(|a| a.trim().parse().ok()).collect();
        self.probe = (v.len() == 3).then(|| Vec3::new(v[0], v[1], v[2]));
    }

    /// The time of day to preview (tests and screenshots): "morning", "day", "night" or
    /// "HH:MM".
    pub fn set_period(&mut self, arg: &str) {
        self.hours = crate::platform::parse_clock(arg).unwrap_or(12.0);
    }

    /// The period of the time of day (who lives in the zones, which sounds play).
    fn period(&self) -> Period {
        Period::of_hour(self.hours.rem_euclid(24.0) as u32)
    }

    /// The top bar's time of day: a slider from 0:00 to 23:59, the map lit at it (the game
    /// itself follows the real clock).
    fn time_slider(&mut self, ui: &mut egui::Ui) {
        ui.scope(|ui| {
            ui.spacing_mut().slider_width = 104.0;
            let mut h = self.hours as f64;
            let r = ui
                .add(
                    egui::Slider::new(&mut h, 0.0..=(23.0 + 59.0 / 60.0))
                        .step_by(1.0 / 60.0)
                        .custom_formatter(|v, _| crate::platform::clock_text(v as f32))
                        .custom_parser(|t| crate::platform::parse_clock(t).map(f64::from)),
                )
                .on_hover_text("The time of day to light the map at: the sun, the sky, the lamps and who's about (the game itself follows the real clock)");
            mark("uiTime", &r);
            if r.changed() {
                self.hours = h as f32;
            }
        });
        crate::platform::set_hook("hours", &crate::platform::clock_text(self.hours));
    }

    /// Points the camera (tests and screenshots): "x,z[,distance[,yaw[,pitch]]]".
    /// The Requests window open (`--requests`, `<body data-cmd="requests">`), not while
    /// playing: the window is the editor's.
    pub fn open_requests(&mut self) {
        if self.play {
            return;
        }
        self.requests.open = true;
    }

    pub fn set_view(&mut self, args: &str) {
        let v: Vec<f32> = args.split(',').filter_map(|a| a.trim().parse().ok()).collect();
        if v.len() >= 2 {
            self.cam.target = Vec3::new(v[0], self.level as f32 * self.level_height, v[1]);
        }
        if let Some(&d) = v.get(2) {
            self.cam.distance = d.clamp(5.0, 220.0);
        }
        if let Some(&y) = v.get(3) {
            self.cam.yaw = y;
        }
        if let Some(&p) = v.get(4) {
            self.cam.pitch = p.clamp(15.0, 89.0);
        }
    }

    fn recentre(&mut self) {
        let (w, h) = (self.map.width as f32, self.map.height as f32);
        let (y, distance) = fit_view(w, h, self.level as f32 * self.level_height, self.map_top() as f32 * self.level_height);
        self.cam.target = Vec3::new(w / 2.0, y, h / 2.0);
        self.cam.distance = distance;
        self.cam.yaw = 0.0;
        self.cam.pitch = 52.0;
    }

    /// The highest level anything on the map reaches: its ground, and its buildings' roofs
    /// (over their top floor).
    fn map_top(&self) -> i32 {
        let ground = self.map.level.iter().map(|&l| l as i32).max().unwrap_or(0);
        let roofs = self.map.buildings.iter().map(|b| b.level as i32 + b.floors.len().max(1) as i32 * content::FLOOR_LEVELS as i32);
        roofs.fold(ground, i32::max)
    }

    fn open(&mut self, id: &str) {
        if !self.dirty && self.step_into(id).is_some() {
            // it was around this one, on the GPU already
            self.recentre();
            self.finish_arrival();
            if self.play {
                if self.walker.is_none() {
                    self.start_walk();
                }
                self.play_camera();
            }
            return;
        }
        let Some(e) = self.content.maps.entry(id) else { return };
        if e.value.chunked() {
            // the cells are in chunk files: fetched, then `poll_loading` opens the map
            let (gx, gz) = e.value.chunk_grid();
            let paths: Vec<String> = (0..gz).flat_map(|z| (0..gx).map(move |x| (x, z))).map(|(x, z)| format!("{}/{}", e.space.dir(), Chunk::path(&e.value.id, x, z))).collect();
            for p in &paths {
                self.files.request(p);
            }
            self.status = format!("Loading {}: {} chunk files", e.value.name, paths.len());
            self.loading = Some(Loading { record: e.value.clone(), space: e.space, paths });
            return;
        }
        self.map = WorldMap::from_record(&e.value);
        self.space = e.space;
        self.after_load();
    }

    /// A chunked map being opened: once every chunk file is here (or isn't there, a blank
    /// square), it's up.
    fn poll_loading(&mut self) {
        let Some(l) = &self.loading else { return };
        if l.paths.iter().any(|p| matches!(self.files.get(p), crate::platform::Load::Pending)) {
            return;
        }
        let l = self.loading.take().unwrap();
        let mut chunks = vec![];
        let mut bad = vec![];
        for p in &l.paths {
            if let crate::platform::Load::Ready(bytes) = self.files.get(p) {
                match serde_json::from_slice::<Chunk>(&bytes) {
                    Ok(c) => chunks.push(c),
                    Err(e) => bad.push(format!("{p}: {e}")),
                }
            }
        }
        self.map = WorldMap::from_chunks(&l.record, &chunks);
        self.space = l.space;
        let laid = self.after_load();
        self.status = match bad.is_empty() {
            true => format!("{}: {} chunk files", self.map.name, chunks.len()),
            false => format!("{}: {} chunk files; unreadable: {}", self.map.name, chunks.len(), bad.join("; ")),
        };
        if laid {
            self.status = format!("{}; {LAID_ON_OPEN}", self.status);
        }
    }

    /// A map opened with buildings the editor hasn't laid yet (saved before the game kept
    /// what's laid: a set's floor tiles, the holes' railings): laid now, once, with the map to
    /// save; the game, playing, lays nothing and draws what's kept. True when any was laid.
    fn bake_opened(&mut self) -> bool {
        if self.play {
            return false;
        }
        let unbaked = self.map.buildings.iter().filter(|b| !b.unbaked(&self.content).is_empty()).count();
        if unbaked == 0 {
            return false;
        }
        let salt = world::bake::detail_salt(self.map.detail_seed());
        let baked = world::bake::bake_buildings_with(&mut self.map.buildings, &self.content, salt);
        // what couldn't be laid stays as it was, said here (and by the content check)
        let n = baked.failed.len();
        let unlaid = (n > 0).then(|| format!("{n} floor{} couldn't be laid: {}", if n == 1 { "" } else { "s" }, baked.failed.iter().map(|e| e.why.as_str()).collect::<Vec<_>>().join("; ")));
        if !baked.changed {
            if let Some(u) = unlaid {
                self.status = u;
            }
            return false;
        }
        self.dirty = true;
        self.need_buildings = true;
        self.status = format!("{unbaked} building{}: {LAID_ON_OPEN}{}", if unbaked == 1 { "" } else { "s" }, unlaid.map(|u| format!("; {u}")).unwrap_or_default());
        true
    }

    /// Everything a map opened needs put right, and whether its buildings were laid.
    fn after_load(&mut self) -> bool {
        self.map.know_doors(&self.content);
        (self.placed_lights, self.placed_sounds, self.along_hook) = (None, None, None);
        self.placed_vfx_stale = true;
        self.load_spawns();
        self.zone_sel = None;
        self.vfx_place.sel = None;
        self.water_sel = None;
        self.walker = None;
        self.extra_changed = true;
        self.draft = None;
        self.floorer.unsolved.clear();
        self.selected_building = None;
        self.dirty = false;
        self.undo.clear();
        self.redo.clear();
        self.selected = None;
        self.area = None;
        self.dig = Default::default();
        (self.blocks.hit, self.blocks.unsolved) = (None, vec![]);
        self.strokes = strokes::StrokeTool { style: std::mem::take(&mut self.strokes.style), width: self.strokes.width, ..Default::default() };
        self.width_edit = self.map.width as u16;
        self.height_edit = self.map.height as u16;
        self.worlds.levels.clear();
        self.worlds.tiles.clear();
        let flags = std::mem::take(&mut self.story.flags);
        self.story = Default::default();
        self.story.flags = flags;
        self.evt = Default::default();
        self.rebuild_actors();
        let laid = self.bake_opened();
        self.solve.forget_map();
        self.mark_unfit();
        self.everything_changed();
        self.recentre();
        self.finish_arrival();
        if self.play {
            if self.walker.is_none() {
                self.start_walk();
            }
            self.play_camera();
        }
        laid
    }

    /// After another map became the open one, from around it (`around::step_into`): what
    /// belonged to the one before goes, but not the camera, the walker or what's on the GPU.
    fn after_switch(&mut self) {
        self.map.know_doors(&self.content);
        self.load_spawns();
        self.spawner.reset();
        self.zone_sel = None;
        self.water_sel = None;
        self.extra_changed = true;
        self.draft = None;
        self.floorer.unsolved.clear();
        self.selected_building = None;
        self.selected = None;
        self.area = None;
        self.tweak = false;
        self.dirty = false;
        self.undo.clear();
        self.redo.clear();
        self.dig = Default::default();
        (self.blocks.hit, self.blocks.unsolved) = (None, vec![]);
        self.strokes = strokes::StrokeTool { style: std::mem::take(&mut self.strokes.style), width: self.strokes.width, ..Default::default() };
        self.width_edit = self.map.width as u16;
        self.height_edit = self.map.height as u16;
        let flags = std::mem::take(&mut self.story.flags);
        self.story = Default::default();
        self.story.flags = flags;
        self.evt = Default::default();
        self.rebuild_actors();
        self.bake_opened();
        self.solve.forget_map();
        self.mark_unfit();
        self.blocked = None;
        self.swimmable = None;
        self.sea_field = None;
        self.fade = None;
        self.wall_fade = None;
        // what the map before gave off (the new one's squares came with it: `stream` sees
        // nothing of them change)
        (self.placed_lights, self.placed_sounds, self.along_hook) = (None, None, None);
        self.placed_vfx_stale = true;
        self.everything_changed();
        self.need_cells = true;
        self.status = format!("{}: {}", if self.walker.is_some() { "Walking on" } else { "Editing" }, self.map.name);
    }

    fn everything_changed(&mut self) {
        // (the cells' texture too: what an undo takes back was still drawn till the next
        // stroke)
        self.need_cells = true;
        self.need_ground = true;
        self.need_props = true;
        self.need_trees = true;
        self.need_buildings = true;
        // the systems the map and its props play of themselves (an undo taking one back, or
        // a prop playing some): worked out again, those unchanged playing on
        self.placed_vfx_stale = true;
    }

    /// Before a change: what Ctrl+Z goes back to.
    fn checkpoint(&mut self) {
        let t = crate::platform::now_ms();
        // as many steps back as fit in about 40 million cells' worth (80 at most): a map
        // 2048 a side keeps 9 of them; those let go go first, the copy taking their memory
        let keep = (UNDO_CELLS / (self.map.width * self.map.height).max(1)).clamp(4, 80);
        self.redo.clear();
        while self.undo.len() >= keep {
            self.undo.remove(0);
        }
        make_room(&self.map);
        self.undo.push(self.map.clone());
        self.dirty = true;
        stream::cost("checkpoint", t);
    }

    /// After undo or redo: what was selected stays selected if it's still there; cells marked
    /// unsolved aren't (what they were marked against is gone), but the volume and stroke places
    /// whose pieces don't fit the map as it now is are marked again.
    fn keep_selection(&mut self) {
        self.spawner.reset();
        self.floorer.unsolved.clear();
        // a blocks' gesture under way was made on the map as it was: it goes, undone
        self.blocks.gesture = None;
        (self.blocks.opening.drag, self.blocks.opening.erase, self.blocks.opening.aim) = (None, None, None);
        self.mark_unfit();
        self.strokes.grab = None;
        self.strokes.selected = self.strokes.selected.filter(|&i| i < self.map.strokes.len());
        if let Some(d) = &mut self.draft {
            d.unsolved.clear();
        }
        self.zone_sel = self.zone_sel.filter(|&i| i < self.map.zones.len());
        self.vfx_place.sel = self.vfx_place.sel.filter(|&i| i < self.map.vfx.len());
        self.water_sel = self.water_sel.filter(|&i| i < self.spawns.underwater.len());
        self.selected = self.selected.filter(|&i| i < self.map.props.len());
        self.selected_building = self.selected_building.filter(|&i| i < self.map.buildings.len());
        self.ramp.selected = self.ramp.selected.filter(|&i| i < self.map.ramps.len());
        self.evt.actor_sel = self.evt.actor_sel.filter(|&i| i < self.map.actors.len());
        self.evt.event_sel = self.evt.event_sel.filter(|&r| self.event(r).is_some());
        self.rebuild_actors();
    }

    fn undo(&mut self) {
        if let Some(m) = self.undo.pop() {
            self.redo.push(std::mem::replace(&mut self.map, m));
            self.keep_selection();
            self.everything_changed();
            self.dirty = true;
        }
    }

    fn redo(&mut self) {
        if let Some(m) = self.redo.pop() {
            self.undo.push(std::mem::replace(&mut self.map, m));
            self.keep_selection();
            self.everything_changed();
            self.dirty = true;
        }
    }

    fn save(&mut self) {
        if self.review.is_some() {
            self.status = "Reviewing a pull request: nothing is saved".into();
            return;
        }
        self.save_some(true);
    }

    /// Saves the map (`map`: Ctrl+S always does; saving by itself when it's changed) with its
    /// creatures, then whatever else has changed: the props, the world settings, the
    /// abilities, the FX, the templates, the terrains. What was saved goes in the status line.
    fn save_some(&mut self, map: bool) {
        if self.review.is_some() {
            self.status = "Reviewing a pull request: nothing is saved".into();
            return;
        }
        let mut said = vec![];
        if map {
            if !self.save_map() {
                return;
            }
            said.push(std::mem::take(&mut self.status));
            self.note_saved_map();
            if let Some(note) = self.save_spawns() {
                said.push(note);
            }
            self.note_saved(&["spawns"]);
        }
        let parts = [
            (self.assets.changed() > 0, Self::save_assets as fn(&mut Self), ["props", "creatures", "items"].as_slice()),
            (self.post_changed(), Self::save_post, ["settings"].as_slice()),
            (!self.abilities.dirty.is_empty(), Self::save_abilities, ["moves"].as_slice()),
            (!self.tl.fx_dirty.is_empty(), Self::save_fx, ["fx"].as_slice()),
            (!self.tpl.dirty.is_empty(), Self::save_templates, ["templates"].as_slice()),
            (!self.terrains_dirty.is_empty(), Self::save_terrains, ["terrains"].as_slice()),
            (!self.vfx_dirty.is_empty(), Self::save_vfx, ["vfx", "emitters"].as_slice()),
        ];
        for (changed, save, collections) in parts {
            if changed {
                save(self);
                said.push(std::mem::take(&mut self.status));
                self.note_saved(collections);
            }
        }
        said.retain(|s| !s.is_empty());
        if !said.is_empty() {
            self.status = said.join(" · ");
        }
    }

    /// Writes the map (a chunked one's squares too): false when it isn't (the status line says
    /// why).
    fn save_map(&mut self) -> bool {
        let (record, chunks) = self.map.records();
        if !slug_ok(&record.id) {
            self.status = format!("Not saved: the id \"{}\" must be lowercase letters, digits, _ or -", record.id);
            return false;
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let root = std::path::PathBuf::from(std::env::var("GAME_ROOT").unwrap_or_else(|_| ".".into()));
            let written = content::disk::save(&root, Space::Content, &record).and_then(|path| {
                if record.chunked() {
                    content::disk::save_chunks(&root, Space::Content, &record, &chunks).map(|(w, gone)| format!("Saved {} and {w} chunk file{} ({gone} removed)", path.display(), if w == 1 { "" } else { "s" }))
                } else {
                    let gone = content::disk::remove_chunks(&root, Space::Content, &record.id);
                    Ok(if gone > 0 { format!("Saved {} as rows; {gone} chunk files removed", path.display()) } else { format!("Saved {}", path.display()) })
                }
            });
            match written {
                Ok(msg) => self.status = msg,
                Err(e) => {
                    self.status = format!("Not saved: {e}");
                    return false;
                }
            }
            // the next opening reads the files as they are now
            let (gx, gz) = record.chunk_grid();
            for z in 0..gz {
                for x in 0..gx {
                    self.files.forget(&format!("{}/{}", Space::Content.dir(), Chunk::path(&record.id, x, z)));
                }
            }
        }
        #[cfg(target_arch = "wasm32")]
        {
            const JSON: &str = "application/json";
            let dir = Space::Content.dir();
            let name = format!("{}.json", record.id);
            let mut result = saving::browser_save(&format!("{dir}/data/maps/{name}"), &name, content::to_text(&record).into_bytes(), JSON);
            let mut squares = 0;
            for c in &chunks {
                if result.is_err() {
                    break;
                }
                let path = format!("{dir}/{}", Chunk::path(&record.id, c.chunk[0], c.chunk[1]));
                let bytes = content::to_text(c).into_bytes();
                // kept: a square just as the site (or this browser) has it stays as it is
                if saving::keeps() && self.files.peek(&path).is_some_and(|b| *b == bytes) {
                    continue;
                }
                squares += 1;
                self.files.insert(&path, bytes.clone());
                result = saving::browser_save(&path, &format!("{}_{}.json", c.chunk[0], c.chunk[1]), bytes, JSON);
            }
            // the squares kept here that the map hasn't any more (it's smaller now)
            if saving::keeps() {
                let ours = format!("{dir}/data/maps/{}/", record.id);
                let now: std::collections::HashSet<String> = chunks.iter().map(|c| format!("{dir}/{}", Chunk::path(&record.id, c.chunk[0], c.chunk[1]))).collect();
                for path in crate::keep::files().into_keys().filter(|p| p.starts_with(&ours) && !now.contains(p)) {
                    crate::keep::forget(&path);
                }
            }
            match result {
                Ok(true) if squares > 0 => self.status = format!("Saved {} in this browser, with {squares} of its squares", record.id),
                Ok(true) => self.status = format!("Saved {} in this browser", record.id),
                Ok(false) if chunks.is_empty() => self.status = format!("Downloaded {name}: put it in content/data/maps/"),
                Ok(false) => self.status = format!("Downloaded {name} (for content/data/maps/) and {} chunk files (for content/data/maps/{}/)", chunks.len(), record.id),
                Err(e) => {
                    self.status = format!("Not saved: {e}");
                    return false;
                }
            }
        }
        let mut c = (*self.content).clone();
        c.maps.put(record, Space::Content);
        c.sort();
        self.content = Arc::new(c);
        self.space = Space::Content;
        self.dirty = false;
        true
    }

    // ------------------------------------------------------------ the GPU

    // ------------------------------------------------------------ picking

    fn ray(&self, pos: egui::Pos2) -> Option<(Vec3, Vec3)> {
        let r = self.viewport;
        if r.width() < 1.0 || !r.contains(pos) {
            return None;
        }
        let x = (pos.x - r.left()) / r.width() * 2.0 - 1.0;
        let y = 1.0 - (pos.y - r.top()) / r.height() * 2.0;
        let inv = self.view_proj.inverse();
        let near = inv * Vec4::new(x, y, 0.0, 1.0);
        let far = inv * Vec4::new(x, y, 1.0, 1.0);
        let (near, far) = (near.truncate() / near.w, far.truncate() / far.w);
        Some((near, (far - near).normalize()))
    }

    fn plane(origin: Vec3, dir: Vec3, y: f32) -> Option<Vec3> {
        if dir.y.abs() < 1e-5 {
            return None;
        }
        let t = (y - origin.y) / dir.y;
        (t > 0.0).then(|| origin + dir * t)
    }

    /// The first cell top the ray meets on a map (the one open, or as it was).
    fn ground(map: &WorldMap, lh: f32, origin: Vec3, dir: Vec3) -> Option<(i32, i32)> {
        let floors = || map.level.iter().copied().filter(|&l| l != content::ABYSS);
        let top = floors().max().unwrap_or(0) as f32 * lh;
        // the lowest ground (0 at most); the Abyss, which has no floor, is picked there
        let low = lowest_floor(map) as f32 * lh;
        // start where the ray comes down to the highest ground
        let mut t = if origin.y > top && dir.y < 0.0 { (origin.y - top) / -dir.y } else { 0.0 };
        for _ in 0..6000 {
            let p = origin + dir * t;
            if p.y < low - 1.0 {
                return None;
            }
            let (x, z) = (p.x.floor() as i32, p.z.floor() as i32);
            if let Some(l) = map.level_at(x, z) {
                let y = if l == content::ABYSS { low } else { map.ground_y(p.x, p.z, l, lh) };
                if p.y <= y + 0.001 {
                    return Some((x, z));
                }
            }
            t += 0.05;
        }
        None
    }

    fn prop_box(&self, p: &Placed) -> Option<(Vec3, Vec3)> {
        let prop = self.content.props.get(&p.prop)?;
        // along a ramp: the ramp's cells, from its foot's level up past its top's
        if let Some(r) = self.map.along_ramp(p, prop) {
            let lh = self.level_height;
            let top = p.level as f32 * lh;
            let (x0, z0) = (r.at[0] as f32, r.at[1] as f32);
            return Some((Vec3::new(x0, top - lh, z0), Vec3::new(x0 + r.size[0] as f32, top + 0.3, z0 + r.size[1] as f32)));
        }
        let quarter = ((p.turn / 90.0).round() as i64).rem_euclid(2) == 1;
        let (w, d) = if quarter { (prop.footprint[1], prop.footprint[0]) } else { (prop.footprint[0], prop.footprint[1]) };
        let s = if prop.scalable() { p.scale as f32 } else { 1.0 };
        let half = Vec3::new(w as f32 / 2.0, 0.0, d as f32 / 2.0) * s;
        let base = self.map.prop_foot(p, self.level_height);
        Some((base - half, base + half + Vec3::Y * (prop.height as f32 * s).max(0.3)))
    }

    fn pick_prop(&self, origin: Vec3, dir: Vec3) -> Option<(f32, usize)> {
        let mut best: Option<(f32, usize)> = None;
        for (i, p) in self.map.props.iter().enumerate() {
            let Some((lo, hi)) = self.prop_box(p) else { continue };
            let inv = dir.recip();
            let (t1, t2) = ((lo - origin) * inv, (hi - origin) * inv);
            let (tmin, tmax) = (t1.min(t2).max_element(), t1.max(t2).min_element());
            if tmax >= tmin.max(0.0) && best.map(|(t, _)| tmin < t).unwrap_or(true) {
                best = Some((tmin, i));
            }
        }
        best
    }

    /// Where a prop's centre goes for a point: its footprint on whole cells.
    fn snap(&self, prop: &str, turn: f32, p: Vec3) -> [f64; 2] {
        let fp = self.content.props.get(prop).map(|q| q.footprint).unwrap_or([1, 1]);
        let quarter = ((turn / 90.0).round() as i64).rem_euclid(2) == 1;
        let (w, d) = if quarter { (fp[1] as f64, fp[0] as f64) } else { (fp[0] as f64, fp[1] as f64) };
        let x = (p.x as f64 - w / 2.0 + 0.5).floor() + w / 2.0;
        let z = (p.z as f64 - d / 2.0 + 0.5).floor() + d / 2.0;
        [x, z]
    }

    // ------------------------------------------------------------ the tools

    fn brush_cells(&self, centre: (i32, i32)) -> Vec<(i32, i32)> {
        let mut out = vec![];
        for dz in -self.brush..=self.brush {
            for dx in -self.brush..=self.brush {
                if self.map.inside(centre.0 + dx, centre.1 + dz) {
                    out.push((centre.0 + dx, centre.1 + dz));
                }
            }
        }
        out
    }

    /// The cells from the stroke's last one to this one (Bresenham), this one last.
    fn line_to(&mut self, to: (i32, i32)) -> Vec<(i32, i32)> {
        let from = self.last_cell.replace(to).unwrap_or(to);
        let (dx, dz) = ((to.0 - from.0).abs(), -(to.1 - from.1).abs());
        let (sx, sz) = ((to.0 - from.0).signum(), (to.1 - from.1).signum());
        let (mut x, mut z, mut err) = (from.0, from.1, dx + dz);
        let mut out = vec![];
        loop {
            out.push((x, z));
            if (x, z) == to || out.len() > 1024 {
                return out;
            }
            let e2 = 2 * err;
            if e2 >= dz {
                err += dz;
                x += sx;
            }
            if e2 <= dx {
                err += dx;
                z += sz;
            }
        }
    }

    fn paint_ground(&mut self, centre: (i32, i32)) {
        let fresh = !self.map.terrains.contains(&self.terrain);
        let t = self.map.terrain_index(&self.terrain);
        let tall = |ed: &MapEditor, i: u16| ed.content.terrains.get(&ed.map.terrains[i as usize]).map(|t| t.pattern == "tall").unwrap_or(false);
        let (said, mut sunk) = (self.status.clone(), false);
        for (x, z) in self.brush_cells(centre) {
            let i = self.map.index(x, z).unwrap();
            let old = self.map.terrain[i];
            if old != t {
                if tall(self, old) || tall(self, t) {
                    self.need_ground = true;
                }
                self.map.terrain[i] = t;
                self.need_cells = true;
                self.stroke_ground = true;
            }
            let level = if self.abyss { content::ABYSS } else { self.level };
            if (self.set_level || self.abyss) && self.map.level[i] != level {
                // a jump's ends keep their level (one level, the two of them): their ground
                // paints, no more
                if self.map.jump_end(x, z) {
                    self.status = "A jump's ends keep their level: take the jump away to raise or sink them (their ground still paints)".into();
                    continue;
                }
                if self.abyss {
                    if let Some(why) = self.abyss_taken(x, z) {
                        self.status = format!("Nothing can stand on the Abyss: {why} is at {x}, {z} (its ground still paints)");
                        continue;
                    }
                }
                self.map.set_level(x, z, level);
                sunk |= level < 0 && level != content::ABYSS;
                self.need_ground = true;
                self.stroke_ground = true;
                // what stood on the old ground keeps standing on it
                self.need_trees = true;
                // a ramp's cells are on one level: one painted to another, it's gone (and what
                // lay along it)
                if let Some(r) = self.map.ramps.iter().position(|r| r.has(x, z)) {
                    let gone = self.take_ramp(r);
                    self.ramp.selected = None;
                    self.need_props = true;
                    self.status = format!("The ramp there is gone{}: its cells are on another level now", if gone > 0 { ", with what lay along it" } else { "" });
                }
            }
        }
        if fresh {
            self.need_ground = true;
        }
        // ground raised in front of a wall takes its doors and windows, in the stroke's step
        if self.stroke_ground && !self.map.prune_openings(&self.content).is_empty() {
            self.need_buildings = true;
        }
        // the ocean floor is ground below 0, painted as any other and never refused: with no
        // water beside it, a word (and no water added)
        if sunk && self.status == said && !self.water_near(centre, self.level) {
            self.status = format!("Level {} under no water: nothing shows the sea over it yet; paint water around it (it's painted all the same)", self.level);
        }
    }

    /// A Ground stroke ends: when it changed the ground or its terrain, the detail round what
    /// it changed is laid again, in the stroke's own undo step.
    fn ground_stroke_ends(&mut self) {
        if !self.stroke_ground {
            return;
        }
        self.need_buildings = true;
        if let Some(said) = self.relay_detail() {
            self.status.push_str(&said);
        }
    }

    /// Whether a water terrain lies on the brush's cells or the ring around them, at `level` or
    /// above (a sea over a floor sunk there).
    fn water_near(&self, centre: (i32, i32), level: content::Level) -> bool {
        let r = self.brush + 1;
        (-r..=r).flat_map(|dz| (-r..=r).map(move |dx| (centre.0 + dx, centre.1 + dz))).any(|(x, z)| {
            let up = self.map.level_at(x, z).is_some_and(|l| l != content::ABYSS && l >= level);
            up && self.map.terrain_at(x, z).and_then(|t| self.content.terrains.get(t)).is_some_and(|t| t.walk == "water")
        })
    }

    /// What stands on a cell, that the Abyss can't have under it (a jump's ends are said apart).
    fn abyss_taken(&self, x: i32, z: i32) -> Option<String> {
        let on = |at: [f64; 2]| at[0].floor() as i32 == x && at[1].floor() as i32 == z;
        if let Some(b) = self.map.buildings.iter().find(|b| b.covers((x, z))) {
            return Some(format!("building \"{}\"", b.id));
        }
        if let Some(p) = self.map.props.iter().find(|p| on(p.at)) {
            return Some(format!("\"{}\"", p.prop));
        }
        if let Some(a) = self.map.actors.iter().find(|a| a.at == [x, z]) {
            return Some(format!("actor \"{}\"", a.id));
        }
        if self.map.floors.iter().any(|t| t.cell == [x, z]) {
            return Some("a flooring".into());
        }
        None
    }

    /// The level a level key goes to: one up or down, from `min_level` to `max_level` (never
    /// the Abyss: that's the Ground brush's own).
    fn step_level(&self, up: bool) -> content::Level {
        let l = self.level as i32 + if up { 1 } else { -1 };
        l.clamp(self.min_level as i32, self.max_level as i32) as content::Level
    }

    /// Ctrl+wheel over the view (the wheel alone zooms): the level a step a notch, up as the
    /// wheel rolls away, as PageUp and PageDown step it. A line or a page of the wheel, or a
    /// mouse's big step of points, is a notch; a touchpad's small steps add up to one every
    /// `WHEEL_LEVEL` points.
    fn wheel_level(&mut self, unit: egui::MouseWheelUnit, dy: f32) {
        let steps = match unit {
            // (egui's own line between a wheel's notch and a touchpad's glide)
            egui::MouseWheelUnit::Point if dy.abs() < 8.0 => {
                self.wheel_rest += dy;
                let n = (self.wheel_rest / WHEEL_LEVEL).trunc();
                self.wheel_rest -= n * WHEEL_LEVEL;
                n as i32
            }
            _ if dy > 0.0 => 1,
            _ if dy < 0.0 => -1,
            _ => 0,
        };
        for _ in 0..steps.unsigned_abs() {
            self.level = self.step_level(steps > 0);
        }
    }

    fn paint_area(&mut self, centre: (i32, i32), remove: bool) {
        if !remove && self.area.is_none() {
            self.new_area();
        }
        let mark = if remove { 0 } else { self.area.map(|a| a as u8 + 1).unwrap_or(0) };
        for (x, z) in self.brush_cells(centre) {
            let i = self.map.index(x, z).unwrap();
            if self.map.area[i] != mark && (remove || mark > 0) {
                self.map.area[i] = mark;
                self.need_trees = true;
            }
        }
    }

    fn new_area(&mut self) {
        let trees: Vec<String> = self.content.props.iter().filter(|p| p.category == "tree").map(|p| p.id.clone()).collect();
        let n = self.map.tree_areas.len() + 1;
        let seed = (crate::platform::now_ms() as u32).wrapping_mul(2654435761) % 100_000;
        self.map.tree_areas.push(TreeArea { mark: self.map.free_mark(), name: format!("Trees {n}"), trees, seed, ..Default::default() });
        self.area = Some(self.map.tree_areas.len() - 1);
    }

    /// How far a placed prop may stand from its cells' centre ([least x, z], [most x, z]);
    /// None when it fills them (as what lies along a ramp does).
    fn prop_room(&self, i: usize) -> Option<([f64; 2], [f64; 2])> {
        let p = self.map.props.get(i)?;
        let prop = self.content.props.get(&p.prop)?;
        if self.map.along_ramp(p, prop).is_some() {
            return None;
        }
        let scale = if prop.scalable() { p.scale } else { 1.0 };
        let (lo, hi) = world::mesh::offset_room(prop, &self.models, p.turn, scale);
        (hi[0] - lo[0] > 0.02 || hi[1] - lo[1] > 0.02).then_some((lo, hi))
    }

    /// After a turn or a new size: back on whole cells (a quarter turn of a long prop moves
    /// it by half a cell), and within them.
    fn reseat(&mut self, i: usize) {
        let Some(p) = self.map.props.get(i).cloned() else { return };
        // (along a ramp, it's where the ramp is)
        if self.along(i).is_some() {
            return;
        }
        let at = self.snap(&p.prop, p.turn as f32, Vec3::new(p.at[0] as f32, 0.0, p.at[1] as f32));
        let (lo, hi) = self.prop_room(i).unwrap_or(([0.0; 2], [0.0; 2]));
        let q = &mut self.map.props[i];
        q.at = at;
        q.offset = [q.offset[0].clamp(lo[0], hi[0]), q.offset[1].clamp(lo[1], hi[1])];
        self.need_props = true;
    }

    fn turn_selected(&mut self, by: f32) {
        if let Some(i) = self.selected {
            if self.along(i).is_some() {
                self.status = "It lies along its ramp, turned up the ramp's way".into();
                return;
            }
            self.checkpoint();
            let p = &mut self.map.props[i];
            p.turn = ((p.turn as f32 + by).rem_euclid(360.0)) as f64;
            self.reseat(i);
        }
    }

    fn delete_selected(&mut self) {
        if let Some(i) = self.selected.take() {
            if i < self.map.props.len() {
                self.checkpoint();
                self.map.props.remove(i);
                self.need_props = true;
            }
        }
    }

    // ------------------------------------------------------------ the screen

    /// Draws the editor; true when the player asks to go back.
    /// What every frame does first, editing or playing: walking, the creatures, the actors,
    /// the story, the GPU, a map on its way.
    fn begin_frame(&mut self, ctx: &egui::Context, rs: Option<&eframe::egui_wgpu::RenderState>, now: f64) {
        stream::frame_begins();
        let dt = ((now - self.now) / 1000.0).clamp(0.0, 0.05);
        self.now = now;
        self.walk(ctx, now);
        self.tick(now);
        self.tick_vfx(dt);
        self.tick_actors(now);
        self.step_story(ctx, now);
        self.timeline_tick(ctx, now);
        self.ghost_tick(now);
        if let Some(rs) = rs {
            self.sync(rs, now);
        }
        self.poll_loading();
    }

    /// What every frame does last: the dialog box over the view, what's heard, the hooks.
    fn end_frame(&mut self, ctx: &egui::Context, audio: &mut crate::audio::Audio, now: f64) {
        self.dialog_ui(ctx, now);
        let wants = self.sound_wants(now);
        audio.update(&self.files, self.listener(now), &wants, now);
        let shots = std::mem::take(&mut self.story.shots);
        for (file, volume) in shots {
            let space = self.content.maps.entry(&self.map.id).map(|e| e.space).unwrap_or(self.space);
            audio.play_once(&self.files, &space.asset(&file), None, volume, 0.0, now);
        }
        for (path, volume) in std::mem::take(&mut self.tl.shots) {
            audio.play_once(&self.files, &path, None, volume, 0.0, now);
        }
        crate::platform::set_hook("sounds", &audio.playing().to_string());
        crate::platform::set_hook("audio", audio.state());
        crate::platform::set_hook("animated", &self.animated_n.to_string());
        // the particle systems playing on the map, and their particles alive
        crate::platform::set_hook("vfx", &self.systems().map_or(0, |s| s.len()).to_string());
        crate::platform::set_hook("vfxalive", &self.systems().map_or(0, |s| s.alive()).to_string());
        // and their emitters the GPU simulates
        crate::platform::set_hook("vfxgpu", &self.systems().map_or(0, crate::vfx_draw::on_gpu).to_string());
        crate::platform::set_hook("map", &self.map.id);
        crate::platform::set_hook("loading", if self.loading.is_some() { "1" } else { "0" });
        crate::platform::set_hook("status", &self.status);
        stream::frame_ends();
    }

    /// The game's overworld: the map walked, full window, no editing (the app's HUD over it:
    /// the map's name, the keys, its buttons).
    pub fn play_ui(&mut self, ui: &mut egui::Ui, rs: Option<&eframe::egui_wgpu::RenderState>, now: f64, audio: &mut crate::audio::Audio, hours: f32) {
        let ctx = ui.ctx().clone();
        self.hours = hours;
        self.begin_frame(&ctx, rs, now);
        egui::CentralPanel::default().frame(egui::Frame::new()).show(ui, |ui| {
            let (rect, response) = ui.allocate_exact_size(ui.available_size(), Sense::click_and_drag());
            self.viewport = rect;
            self.play_input(ui, &response);
            let frame = self.frame(now, rect);
            ui.painter().add(eframe::egui_wgpu::Callback::new_paint_callback(rect, crate::app::SceneCallback { frame }));
            if self.loading.is_some() {
                ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, "Loading…", egui::FontId::proportional(18.0), Color32::from_white_alpha(200));
            }
        });
        self.end_frame(&ctx, audio, now);
        // the game draws what the editor laid: floors laid and railings put together, never
        let (floors_laid, railings_made) = world::solves::so_far();
        crate::platform::set_hook("solves", &format!("{floors_laid}:{railings_made}"));
        crate::platform::set_hook("wfcsolves", &world::solves::wfc().to_string());
        crate::platform::set_hook("buildings", &self.map.buildings.len().to_string());
    }

    /// A map for the main menu to stand on: played (its creatures and people about, its rigs
    /// moving), with no one walking it.
    pub fn new_backdrop(content: Arc<Content>, map: &str, files: crate::platform::Files) -> MapEditor {
        let mut ed = MapEditor::new(content, Some(map), files);
        ed.play = true;
        ed.creatures_on = true;
        ed.grid = false;
        ed
    }

    /// The main menu's backdrop: the map, full window, under everything, lit at `hours`, the
    /// camera drifting slowly over it (round its middle, turning). Quiet: no sound, no dialog.
    pub fn backdrop(&mut self, ctx: &egui::Context, rs: Option<&eframe::egui_wgpu::RenderState>, now: f64, hours: f32) {
        self.hours = hours;
        let t = ((now - *self.backdrop_t0.get_or_insert(now)) / 1000.0) as f32;
        let (w, h) = (self.map.width as f32, self.map.height as f32);
        let middle = Vec3::new(w / 2.0, 0.0, h / 2.0);
        // one angle, never turning: the view glides sideways across the map and back (a round
        // trip every two and a half minutes), drifting nearer and further more slowly still
        self.cam.yaw = 25.0;
        self.cam.pitch = 34.0;
        self.cam.distance = (w.max(h) * 0.55).clamp(18.0, 40.0);
        self.cam.zoom = 1.0;
        let (right, forward) = self.cam.ground_axes();
        let reach = |axis: Vec3| (axis.x.abs() * w + axis.z.abs() * h) * 0.5;
        let across = (t * std::f32::consts::TAU / 150.0).sin() * reach(right) * 0.6;
        let along = (t * std::f32::consts::TAU / 410.0 + 1.3).sin() * reach(forward) * 0.3;
        let target = middle + right * across + forward * along;
        // at the height of the ground under it (the sea's top over water), gliding there: a
        // hill or a tower near the world's top stays under the camera, not round it
        let ground = self.map.level_at(target.x.floor() as i32, target.z.floor() as i32).map_or(0.0, |l| l.max(0) as f32 * self.level_height);
        let y = if t == 0.0 { ground } else { self.cam.target.y + (ground - self.cam.target.y) * 0.02 };
        self.cam.target = Vec3::new(target.x, y, target.z);
        crate::platform::set_hook("menucam", &format!("{:.3},{:.3},{:.1}", self.cam.target.x, self.cam.target.z, self.cam.yaw));
        self.begin_frame(ctx, rs, now);
        let rect = ctx.content_rect();
        self.viewport = rect;
        let frame = self.frame(now, rect);
        ctx.layer_painter(egui::LayerId::background()).add(eframe::egui_wgpu::Callback::new_paint_callback(rect, crate::app::SceneCallback { frame }));
    }

    /// The backdrop's map is up (its ground on the GPU): the menu can fade it in.
    pub fn backdrop_ready(&self) -> bool {
        self.loading.is_none() && self.gpu.ground.as_ref().is_some_and(|g| g.0 == self.map.id)
    }

    /// The overworld's pointer: the wheel zooms, the middle button turns the view.
    fn play_input(&mut self, ui: &egui::Ui, response: &egui::Response) {
        let (scroll, delta) = ui.input(|i| (i.smooth_scroll_delta.y, i.pointer.delta()));
        if response.hovered() && scroll != 0.0 {
            self.cam.distance = (self.cam.distance * (-scroll * 0.0015).exp()).clamp(10.0, 60.0);
        }
        if response.dragged_by(PointerButton::Middle) {
            self.cam.yaw = (self.cam.yaw - delta.x * 0.3).rem_euclid(360.0);
            self.cam.pitch = (self.cam.pitch + delta.y * 0.2).clamp(25.0, 80.0);
        }
        self.plane_hit = None;
        self.ground_hit = None;
    }

    pub fn ui(&mut self, ui: &mut egui::Ui, rs: Option<&eframe::egui_wgpu::RenderState>, now: f64, audio: &mut crate::audio::Audio) -> Option<Leave> {
        let ctx = ui.ctx().clone();
        self.begin_frame(&ctx, rs, now);
        let mut back = None;
        self.take_drops(&ctx);
        #[cfg(not(target_arch = "wasm32"))]
        self.watch_assets(now);
        self.requests.watch(now);
        self.claude.poll(&ctx, now);
        if let Some(said) = self.claude.said.take() {
            self.status = said;
        }
        // the requests wait for a sign-in: closed while there's none
        if matches!(self.claude.signed, claude::Signed::Out(_)) {
            self.requests.open = false;
        }
        self.keys(&ctx);
        self.autosave(&ctx);
        // the layout told what the panels' own flags say (an ability's Timeline opens its
        // panel, say)
        self.layout_as_opened();
        // the editor's own edits, marked wherever they show (not while a pull request is)
        self.refresh_edits(now);
        egui::Panel::top("maps-top").show(ui, |ui| {
            ui.add_space(4.0);
            // its first row: the panels' toggles at its right end; the rest from the left, one
            // row at the window's first size (1400 wide), more when narrower, rather than
            // buttons off the edge; each kind of them in a border of its own (`group`)
            let height = ui.spacing().interact_size.y + GROUP_EDGE;
            let first = egui::Rect::from_min_size(ui.cursor().min, egui::vec2(ui.available_width(), height));
            // (the first row's groups stop short of the toggles; the rows after it run the whole
            // width: `group` wraps by what each row leaves)
            let room = (first.width() - self.dock.toggles_width - 12.0).max(240.0);
            ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new(TOP_ROW), (first.top(), first.width() - room)));
            ui.allocate_ui_with_layout(egui::vec2(first.width(), height), egui::Layout::left_to_right(egui::Align::Center).with_main_wrap(true), |ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                ui.spacing_mut().button_padding.x = 3.0;
                // where it is: the maps, the way back to the menu
                group(ui, "uiGroupApp", |ui| {
                    ui.label(RichText::new("Maps").size(16.0).strong());
                    if let Some(to) = self.leave_menu(ui) {
                        back = Some(to);
                    }
                });
                // which map
                group(ui, "uiGroupMap", |ui| self.map_picker(ui));
                // what's done to it: kept, undone, done again
                group(ui, "uiGroupEdit", |ui| {
                    let (save, about) = if saving::keeps() {
                        ("Save", "Ctrl+S · kept in this browser, at content/data/maps/<id>.json (the Menu's Saved in this browser): Publish sends it")
                    } else if cfg!(target_arch = "wasm32") {
                        ("Download", "Ctrl+S · downloads the map: put it in content/data/maps/")
                    } else {
                        ("Save", "Ctrl+S · writes content/data/maps/<id>.json")
                    };
                    let s = ui.button(if self.dirty { format!("{save} •") } else { save.to_string() }).on_hover_text(about);
                    mark("uiSave", &s);
                    if s.clicked() {
                        self.save();
                    }
                    self.autosave_toggle(ui);
                    if ui.add_enabled(!self.undo.is_empty(), egui::Button::new("Undo")).on_hover_text("Ctrl+Z").clicked() {
                        self.undo();
                    }
                    if ui.add_enabled(!self.redo.is_empty(), egui::Button::new("Redo")).on_hover_text("Ctrl+Y").clicked() {
                        self.redo();
                    }
                });
                // sent to the game's repository
                group(ui, "uiGroupShare", |ui| {
                    self.publish_buttons(ui);
                    self.review_buttons(ui);
                });
                // signed in to Claude, which the model requests run on
                group(ui, "uiGroupClaude", |ui| self.claude.button(ui));
                // how it shows: the time of day, lamps, sounds, what moves, the grid, the view
                group(ui, "uiGroupView", |ui| {
                    self.time_slider(ui);
                    let lamps = ui.selectable_label(self.lamps, "Lamps").on_hover_text("The lamps lit whatever the time (they light up by night on their own)");
                    mark("uiLamps", &lamps);
                    if lamps.clicked() {
                        self.lamps = !self.lamps;
                    }
                    let sounds = ui.selectable_label(self.sounds_on, "Sounds").on_hover_text("The props' and creatures' sounds and the place's ambience, heard from the walker (or the view)");
                    mark("uiSounds", &sounds);
                    if sounds.clicked() {
                        self.sounds_on = !self.sounds_on;
                    }
                    let animate = ui.selectable_label(self.animate, "Animate").on_hover_text("Rigged props play their animations");
                    mark("uiAnimate", &animate);
                    if animate.clicked() {
                        self.animate = !self.animate;
                    }
                    self.water_toggle(ui);
                    if ui.selectable_label(self.grid, "Grid").on_hover_text("Cell lines on the ground (G)").clicked() {
                        self.grid = !self.grid;
                    }
                    if ui.button("Fit").on_hover_text("The whole map in view (Home)").clicked() {
                        self.recentre();
                    }
                });
                // tried out: its creatures, what's under it, on foot
                group(ui, "uiGroupTry", |ui| {
                    let creatures = ui.selectable_label(self.creatures_on, "Creatures").on_hover_text("Creatures roam their zones");
                    mark("uiCreatures", &creatures);
                    if creatures.clicked() {
                        self.creatures_on = !self.creatures_on;
                        self.spawner.reset();
                    }
                    let debug = ui.selectable_label(self.debug, "Debug").on_hover_text("Every zone, tree area, link and creature path");
                    mark("uiDebug", &debug);
                    if debug.clicked() {
                        self.debug = !self.debug;
                    }
                    let walk = ui.selectable_label(self.walker.is_some(), "Walk").on_hover_text("Try the map on foot: the arrows move, Esc stops");
                    mark("uiWalk", &walk);
                    if walk.clicked() {
                        if self.walker.is_some() {
                            self.stop_walk();
                        } else {
                            self.start_walk();
                        }
                    }
                });
            });
            let locked = if self.review.is_some() {
                vec![(dock::Pane::Requests, "Reviewing a pull request: no model requests here")]
            } else if self.claude.signed.is_in() {
                vec![]
            } else {
                vec![(dock::Pane::Requests, claude::NEEDS)]
            };
            let toggled = dock::toggles(ui, first, &mut self.dock, &locked);
            self.review_dots(ui, &toggled);
            if let Some(r) = toggled.get(&dock::Pane::Requests) {
                self.requests.decorate(ui, r);
            }
            ui.add_space(4.0);
        });
        // what the toggles say
        self.open_as_laid_out();
        egui::Panel::bottom("maps-status").show(ui, |ui| {
            ui.horizontal(|ui| {
                badge(ui, self.space);
                ui.label(RichText::new(format!("{} · {}×{}", self.map.id, self.map.width, self.map.height)).size(12.0));
                if let Some((x, z)) = self.ground_hit {
                    let t = self.map.terrain_at(x, z).unwrap_or("?");
                    let (l, color) = level_text(self.map.level_at(x, z).unwrap_or(0));
                    ui.separator();
                    ui.label(RichText::new(format!("{x}, {z} · {t} ·")).size(12.0).color(Color32::from_gray(150)));
                    ui.label(RichText::new(l).size(12.0).color(color.unwrap_or(Color32::from_gray(150))));
                } else if let Some(id) = self.plane_hit.and_then(|p| self.around_at(p)) {
                    let name = self.around.maps.get(id).map(|n| n.map.name.clone()).unwrap_or_default();
                    ui.separator();
                    ui.label(RichText::new(format!("{name} ({id}) · double-click to edit it")).size(12.0).color(Color32::from_gray(150)));
                }
                if self.debug {
                    ui.separator();
                    ui.label(RichText::new(self.roamer_summary()).size(12.0).color(Color32::from_rgb(255, 170, 90)));
                }
                if !self.status.is_empty() {
                    ui.separator();
                    // room for the frame readout at the right end
                    ui.scope(|ui| {
                        ui.set_max_width((ui.available_width() - 190.0).max(60.0));
                        ui.add(egui::Label::new(RichText::new(&self.status).size(12.0).color(Color32::LIGHT_GRAY)).truncate());
                    });
                }
            });
        });
        // the panels, as laid out: those docked along the bottom first (across the window,
        // under the side ones), then the sides' (each side's outermost first), then the rest
        // as they come
        for p in self.dock.sequence() {
            self.show_pane(ui, p);
        }
        self.light_window(ui);
        self.drops_window(ui);
        self.terrain_window(&ctx);
        self.fx_windows(&ctx);
        self.rename_window(&ctx);
        self.delete_window(&ctx);
        egui::CentralPanel::default().frame(egui::Frame::new()).show(ui, |ui| {
            let (rect, response) = ui.allocate_exact_size(ui.available_size(), Sense::click_and_drag());
            self.viewport = rect;
            crate::platform::set_hook("viewrect", &format!("{:.0},{:.0},{:.0},{:.0}", rect.left(), rect.top(), rect.right(), rect.bottom()));
            self.view_input(ui, &response);
            let frame = self.frame(now, rect);
            ui.painter().add(eframe::egui_wgpu::Callback::new_paint_callback(rect, crate::app::SceneCallback { frame }));
        });
        // the Build tool's toolbar, over the view's foot
        self.build_toolbar(&ctx);
        // a panel being dragged: the targets on the view's sides, and where it lands
        self.dock.settle(&ctx, self.viewport);
        self.welcome_modal(&ctx);
        self.publish_window(&ctx);
        self.review_window(&ctx);
        self.claude.window(&ctx, now);
        #[cfg(target_arch = "wasm32")]
        self.kept_window(&ctx);
        self.dock.keep(now);
        self.end_frame(&ctx, audio, now);
        crate::platform::set_hook("mapsize", &format!("{}x{}", self.map.width, self.map.height));
        crate::platform::set_hook("chunked", if self.map.chunk > 0 { "1" } else { "0" });
        crate::platform::set_hook("props", &self.map.props.len().to_string());
        crate::platform::set_hook("areas", &self.map.tree_areas.len().to_string());
        crate::platform::set_hook("level", &self.level.to_string());
        crate::platform::set_hook("dirty", if self.dirty { "1" } else { "0" });
        // how often floors were laid and railings put together so far (`world::solves`): in
        // the game, never; in the editor, as buildings are designed or old maps opened
        let (floors_laid, railings_made) = world::solves::so_far();
        crate::platform::set_hook("solves", &format!("{floors_laid}:{railings_made}"));
        crate::platform::set_hook("wfcsolves", &world::solves::wfc().to_string());
        crate::platform::set_hook("buildings", &self.map.buildings.len().to_string());
        crate::platform::set_hook("zones", &self.map.zones.len().to_string());
        crate::platform::set_hook("links", &self.map.links.len().to_string());
        let step = match self.draft.as_ref().map(|d| d.step) {
            Some(build::Step::Footprint) => "footprint",
            Some(build::Step::Design) => "design",
            None => "",
        };
        crate::platform::set_hook("build", step);
        let draft = self.draft.as_ref().map(|d| {
            let f = &d.b.floors[d.floor];
            format!("floors:{};floor:{};openings:{};inside:{};pillars:{}", d.b.floors.len(), d.floor + 1, f.openings.len(), f.props.len(), d.b.pillars.len())
        });
        crate::platform::set_hook("draft", &draft.unwrap_or_default());
        let rooms = self.draft.as_ref().map(|d| {
            let wall = d.wall.map(|w| format!("{},{},{}", w.0, w.1, w.2)).unwrap_or_default();
            let inner = d.b.anchors.iter().filter(|a| a.inside).count();
            let stairs = |id: &str| self.stairs_footprint(id);
            let (holes, roof) = (d.b.stairwells(d.floor, &stairs).len(), d.b.stairwells(d.b.floors.len(), &stairs).len());
            format!("wall:{wall};inner:{inner};outer:{};outside:{};holes:{holes};roof:{roof};sel:{:?}", d.b.anchors.len() - inner, d.b.outside.len(), d.sel)
        });
        crate::platform::set_hook("rooms", &rooms.unwrap_or_default());
        let selection = match (self.selected, self.selected_building) {
            (_, Some(i)) => format!("building:{i}"),
            (Some(i), None) => format!("prop:{i}"),
            _ => String::new(),
        };
        crate::platform::set_hook("selection", &selection);
        let selprop = self.selected.and_then(|i| self.map.props.get(i)).map(|p| format!("{:.2},{:.2};{:.2},{:.2}", p.at[0], p.at[1], p.offset[0], p.offset[1]));
        crate::platform::set_hook("selprop", &selprop.unwrap_or_default());
        if let Some(b) = self.selected_building.and_then(|i| self.map.buildings.get(i)) {
            crate::platform::set_hook("bat", &format!("{},{}", b.at[0], b.at[1]));
            crate::platform::set_hook("bcells", &b.cells.join("/"));
            crate::platform::set_hook("anchors", &b.anchors.len().to_string());
        }
        crate::platform::set_hook("tool", self.tool.key());
        // the Dig tool (the checks): the block under the pointer, the hollows
        crate::platform::set_hook("dighit", &self.dig.hit.map(|(x, z, s)| format!("{x},{z},{s}")).unwrap_or_default());
        crate::platform::set_hook("voids", &self.map.voids.iter().map(|v| format!("{},{},{},{}", v.at[0], v.at[1], v.from, v.to)).collect::<Vec<_>>().join(";"));
        self.blocks_hooks();
        self.openings_hooks();
        self.strokes_hooks();
        self.solve_hooks();
        self.ramp_hooks();
        self.jump_hooks();
        self.vfx_place_hooks();
        // a pull request chosen to review: the app opens it in an editor of its own; the review
        // left: the app brings the editor back as it was parked
        if self.review_enter.is_some() {
            back = Some(Leave::Review);
        }
        if std::mem::take(&mut self.review_leave) {
            back = Some(Leave::EndReview);
        }
        back
    }

    /// Whether anything of the editor's waits to be saved.
    fn any_unsaved(&self) -> bool {
        self.dirty || self.assets.changed() > 0 || self.post_changed() || !self.abilities.dirty.is_empty() || !self.tl.fx_dirty.is_empty() || !self.tpl.dirty.is_empty() || !self.terrains_dirty.is_empty() || !self.vfx_dirty.is_empty() || self.worlds.dirty
    }

    /// The editor's own edits since the last save (`edits`), as a review is told, looked
    /// for a few times a second while something's unsaved (the map open as it is now, the
    /// rest from the content): what the marks show when no pull request is under review.
    fn refresh_edits(&mut self, now: f64) {
        if self.review.is_some() {
            self.edits = None;
            return;
        }
        if !self.any_unsaved() && self.edits.is_none() {
            return;
        }
        if now - self.edits_at < 400.0 {
            return;
        }
        self.edits_at = now;
        let mut current = (*self.content).clone();
        // (the map open as it is now, once it's been edited; else as the content has it)
        if self.dirty {
            let space = self.content.maps.entry(&self.map.id).map_or(Space::Content, |e| e.space);
            current.maps.put(self.map.records().0, space);
        }
        let edits = content::diff::Review::between(&self.saved, &current);
        self.edits = (!edits.is_empty()).then(|| Arc::new(edits));
    }

    /// Collections written: as saved now (their marks go).
    pub(super) fn note_saved(&mut self, collections: &[&str]) {
        let mut saved = (*self.saved).clone();
        for c in collections {
            saved.take_collection(&self.content, c);
        }
        self.saved = Arc::new(saved);
        self.edits_at = 0.0;
    }

    /// Some records of a collection written (maps, templates or terrains): as saved now, the
    /// rest of the collection as it was.
    pub(super) fn note_saved_records(&mut self, collection: &str, ids: &[String]) {
        if ids.is_empty() {
            return;
        }
        let mut saved = (*self.saved).clone();
        for id in ids {
            match collection {
                "maps" => {
                    if let Some(e) = self.content.maps.entry(id) {
                        saved.maps.put(e.value.clone(), e.space);
                    }
                }
                "templates" => {
                    if let Some(e) = self.content.templates.entry(id) {
                        saved.templates.put(e.value.clone(), e.space);
                    }
                }
                "terrains" => {
                    if let Some(e) = self.content.terrains.entry(id) {
                        saved.terrains.put(e.value.clone(), e.space);
                    }
                }
                _ => {}
            }
        }
        self.saved = Arc::new(saved);
        self.edits_at = 0.0;
    }

    /// A record removed for good (its file gone): no longer anything to save.
    pub(super) fn note_saved_removed(&mut self, collection: &str, id: &str) {
        let mut saved = (*self.saved).clone();
        saved.remove_file(&format!("{collection}/{id}.json"));
        self.saved = Arc::new(saved);
        self.edits_at = 0.0;
    }

    /// The map open written: as saved now.
    pub(super) fn note_saved_map(&mut self) {
        let mut saved = (*self.saved).clone();
        let space = self.content.maps.entry(&self.map.id).map_or(Space::Content, |e| e.space);
        saved.maps.put(self.map.records().0, space);
        self.saved = Arc::new(saved);
        self.edits_at = 0.0;
    }

    /// A panel's own open flag (its module's), for those that have one.
    fn pane_flag(&self, p: dock::Pane) -> Option<bool> {
        Some(match p {
            dock::Pane::Assets => self.assets.open,
            dock::Pane::World => self.worlds.open,
            dock::Pane::Timeline => self.tl.open,
            dock::Pane::Requests => self.requests.open,
            dock::Pane::Post => self.post.open,
            dock::Pane::Abilities => self.abilities.open,
            dock::Pane::Builds => self.builds.open,
            dock::Pane::Json => self.json.open,
            dock::Pane::Vfx => self.vfx_edit.open,
            dock::Pane::Toolbox | dock::Pane::Inspector => return None,
        })
    }

    fn set_pane_flag(&mut self, p: dock::Pane, open: bool) {
        match p {
            dock::Pane::Assets => self.assets.open = open,
            dock::Pane::World => self.worlds.open = open,
            dock::Pane::Timeline => self.tl.open = open,
            dock::Pane::Requests => self.requests.open = open,
            dock::Pane::Post => self.post.open = open,
            dock::Pane::Abilities => self.abilities.open = open,
            dock::Pane::Builds => self.builds.open = open,
            dock::Pane::Json => self.json.open = open,
            dock::Pane::Vfx => self.vfx_edit.open = open,
            dock::Pane::Toolbox | dock::Pane::Inspector => {}
        }
    }

    /// The panels' own flags as the layout has them (the layout is what's kept).
    fn open_as_laid_out(&mut self) {
        for p in dock::Pane::ALL {
            let open = self.dock.is_open(p);
            self.set_pane_flag(p, open);
        }
    }

    /// The layout told what the panels' own flags say (something opened one).
    fn layout_as_opened(&mut self) {
        for p in dock::Pane::ALL {
            if let Some(open) = self.pane_flag(p) {
                self.dock.set_open(p, open);
            }
        }
    }

    /// One of the panels, as the layout has it: `pane` for those the editor fills itself,
    /// their own windows for the rest (the Requests' says what to use after, the Builds' what
    /// the status line says).
    fn show_pane(&mut self, ui: &mut egui::Ui, p: dock::Pane) {
        match p {
            dock::Pane::Assets => self.pane(ui, p, "Assets", |ed, ui| ed.assets_panel(ui)),
            dock::Pane::World => self.pane(ui, p, "World", |ed, ui| ed.worlds_panel(ui)),
            dock::Pane::Timeline => self.pane(ui, p, "Timeline", |ed, ui| ed.timeline_panel(ui)),
            dock::Pane::Json => self.pane(ui, p, "JSON", |ed, ui| ed.json_panel(ui)),
            dock::Pane::Vfx => self.pane(ui, p, "Visual effects", |ed, ui| ed.vfx_panel(ui)),
            dock::Pane::Toolbox => self.pane(ui, p, "Toolbox", |ed, ui| {
                ed.toolbar(ui);
                // painting, the brush pinned under what scrolls
                if ed.painting() {
                    egui::Panel::bottom(egui::Id::new("toolbox-brush"))
                        .resizable(false)
                        .show_separator_line(false)
                        .frame(egui::Frame::new().inner_margin(egui::Margin { left: 0, right: 0, top: 4, bottom: 4 }))
                        .show(ui, |ui| ed.brush_box(ui));
                }
                // (clear of the scroll bar, which floats over what's under it)
                egui::ScrollArea::vertical().show(ui, |ui| egui::Frame::new().inner_margin(egui::Margin { left: 0, right: 8, top: 0, bottom: 0 }).show(ui, |ui| ed.tools_panel(ui)));
            }),
            dock::Pane::Inspector => self.pane(ui, p, "Inspector", |ed, ui| {
                // as wide as it's made (it fits the rows to its width), else it scrolls
                let shown = egui::ScrollArea::both().auto_shrink([false, false]).show(ui, |ui| ed.inspector(ui));
                crate::platform::set_hook("inspectorfits", if shown.content_size.x <= shown.inner_rect.width() + 1.0 { "1" } else { "" });
            }),
            dock::Pane::Post => self.post_window(ui),
            dock::Pane::Abilities => self.abilities_window(ui),
            dock::Pane::Requests => {
                let mut requests = self.dock.get(p);
                let used = self.requests.window(ui, &mut requests, &self.content);
                requests.open = self.requests.open;
                self.dock.set(p, requests);
                if let Some(id) = used {
                    if let Some(set) = world::floors::set_of(&self.content, &id).map(str::to_string) {
                        // a set of floor tiles: the Ground tool's Floors tab lays it
                        self.tool = Tool::Ground;
                        (self.ramp.on, self.floorer.on, self.jump.on, self.ramp.drag) = (false, true, false, None);
                        self.floorer.brush = format!("{}{set}", floors::SET);
                        self.status = format!("{}: the Floors tab lays it out of doors (in a building, the Build tool's Flooring)", floors::set_name(&set));
                    } else {
                        self.use_prop(&id);
                        self.tool = Tool::Place;
                        self.status = format!("{id}: the Place tool puts it down");
                    }
                }
                if let Some(said) = self.requests.said.take() {
                    self.status = said;
                }
                if std::mem::take(&mut self.requests.sign_in) {
                    self.claude.open = true;
                }
                // what a run made in the cloud (the browser's): its props and models, saved at once
                #[cfg(target_arch = "wasm32")]
                {
                    let made = self.requests.take_made();
                    if !made.is_empty() {
                        for (path, bytes) in made {
                            self.take_made(&path, bytes);
                        }
                        self.save_assets();
                    }
                }
            }
            dock::Pane::Builds => {
                let mut builds = self.dock.get(p);
                if let Some(said) = self.builds.window(ui, &mut builds) {
                    self.status = said;
                }
                builds.open = self.builds.open;
                self.dock.set(p, builds);
            }
        }
    }

    /// One of the panels as the layout has it (`dock::show`), `add` filling it; its own flag
    /// kept in step (closed by its header, its window or a button of its own).
    fn pane(&mut self, ui: &mut egui::Ui, p: dock::Pane, title: &str, add: impl FnOnce(&mut MapEditor, &mut egui::Ui)) {
        let mut st = self.dock.get(p);
        dock::show(ui, &mut st, p, title, |ui| add(self, ui));
        if let Some(open) = self.pane_flag(p) {
            st.open = st.open && open;
        }
        self.set_pane_flag(p, st.open);
        self.dock.set(p, st);
    }

    fn map_picker(&mut self, ui: &mut egui::Ui) {
        let ids: Vec<(String, String, Space)> = self.content.maps.entries().iter().map(|e| (e.value.id.clone(), e.value.name.clone(), e.space)).collect();
        let mut open = None;
        egui::ComboBox::from_id_salt("map-pick").selected_text(format!("{} ({})", self.map.name, self.map.id)).show_ui(ui, |ui| {
            for (id, name, space) in &ids {
                let tag = if *space == Space::Temporary { " · temporary" } else { "" };
                if ui.selectable_label(*id == self.map.id, format!("{name} ({id}){tag}")).clicked() {
                    open = Some(id.clone());
                }
            }
        });
        if let Some(id) = open {
            if self.dirty {
                self.status = format!("Unsaved changes on {}: save them, or pick it again to drop them", self.map.id);
                self.dirty = false;
            } else {
                self.open(&id);
            }
        }
        if ui.button("New").on_hover_text("A new map").clicked() {
            self.new_map = Some(NewMap { id: String::new(), name: String::new(), width: 32, height: 24, terrain: self.terrain.clone(), chunked: false });
        }
    }

    /// The tools and the level, at the top of the left panel.
    fn toolbar(&mut self, ui: &mut egui::Ui) {
        for row in Tool::ALL.chunks(3) {
            ui.horizontal(|ui| {
                for (tool, name, help) in row {
                    let r = ui.add_sized([72.0, 22.0], egui::Button::selectable(self.tool == *tool, *name)).on_hover_text(tool_tip(*tool, help));
                    if r.clicked() {
                        self.tool = *tool;
                    }
                }
            });
        }
        // the elevation field, on one line: below 0, one down, the level (back to 0), one up, above 0;
        // its sliders share the room the rest of the row (measured last frame) leaves, so the
        // row never widens the panel
        let (min, max) = (self.min_level, self.max_level);
        let sliders = (min < 0) as usize + (max > 0) as usize;
        let fixed_id = ui.id().with("level_field_fixed");
        let fixed = ui.data(|d| d.get_temp::<f32>(fixed_id)).unwrap_or(LEVEL_FIELD_FIXED);
        let slider_width = level_slider_width(ui.available_width(), fixed, sliders);
        let row = ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 3.0;
            ui.spacing_mut().button_padding = egui::vec2(5.0, 1.0);
            ui.spacing_mut().slider_width = slider_width;
            let about = format!("Level {}: {:.1} cells up · PageUp / PageDown", self.level, self.level as f32 * self.level_height);
            let [neg, pos] = level_sliders(self.level);
            let mut picked = level_slider(ui, neg, min..=-1, &about, "uiLevelNeg");
            let r = ui.add_enabled(self.level > min, egui::Button::new(RichText::new("⏴").size(11.5))).on_hover_text(&about);
            mark("uiLevelDown", &r);
            if r.clicked() {
                picked = Some(self.step_level(false));
            }
            let mut text = RichText::new(if self.level == 0 { "0".to_string() } else { format!("{:+}", self.level) }).size(11.5).strong();
            if let (_, Some(c)) = level_text(self.level) {
                text = text.color(c);
            }
            let r = ui.add(egui::Button::new(text).frame_when_inactive(false).min_size(egui::vec2(28.0, 0.0))).on_hover_text(format!("{about} · click: back to 0"));
            mark("uiLevel", &r);
            if r.clicked() {
                picked = Some(0);
            }
            let r = ui.add_enabled(self.level < max, egui::Button::new(RichText::new("⏵").size(11.5))).on_hover_text(&about);
            mark("uiLevelUp", &r);
            if r.clicked() {
                picked = Some(self.step_level(true));
            }
            if let Some(l) = level_slider(ui, pos, 1..=max, &about, "uiLevelPos") {
                picked = Some(l);
            }
            if let Some(l) = picked {
                (self.level, self.abyss) = (l, false);
            }
            // the Abyss: not a level the tools stand on, but what the Ground brush paints
            ui.separator();
            let r = ui.selectable_label(self.abyss, RichText::new("Abyss").size(11.5).color(ABYSS_RED)).on_hover_text(format!("{ABYSS_ABOUT} Paints with the Ground brush; the tools keep working on level {}.", self.level));
            mark("uiAbyssLevel", &r);
            if r.clicked() {
                self.abyss = !self.abyss;
                if self.abyss {
                    self.tool = Tool::Ground;
                }
            }
        });
        let measured = row.response.rect.width() - slider_width * sliders as f32;
        ui.data_mut(|d| d.insert_temp(fixed_id, measured));
        ui.add_space(2.0);
        ui.separator();
    }

    fn tools_panel(&mut self, ui: &mut egui::Ui) {
        if self.new_map.is_some() {
            self.new_map_panel(ui);
        }
        match self.tool {
            Tool::Select => {
                section(ui, "Select");
                hint(ui, "Click a prop or a building: the inspector shows it. Drag it to move it to other cells (where there's room), Q/E turn it, Delete removes it. A prop's Tweak (in its panel) moves it within its cells instead.");
                self.templates_panel(ui);
            }
            Tool::Ground => self.ground_panel(ui),
            Tool::Place => self.place_panel(ui),
            Tool::Trees => self.trees_panel(ui),
            Tool::Build => self.build_panel(ui),
            Tool::Zones => self.zones_panel(ui),
            Tool::Events => self.events_panel(ui),
            Tool::Dig => self.dig_panel(ui),
            Tool::Strokes => self.strokes_panel(ui),
            Tool::Effects => self.vfx_place_panel(ui),
        }
        ui.add_space(8.0);
    }

    fn new_map_panel(&mut self, ui: &mut egui::Ui) {
        let Some(nm) = &mut self.new_map else { return };
        let mut create = false;
        let mut cancel = false;
        ui.group(|ui| {
            ui.label(RichText::new("New map").strong());
            ui.horizontal(|ui| {
                ui.label("Id");
                ui.text_edit_singleline(&mut nm.id);
            });
            ui.horizontal(|ui| {
                ui.label("Name");
                ui.text_edit_singleline(&mut nm.name);
            });
            ui.horizontal(|ui| {
                ui.label("Size");
                ui.add(egui::DragValue::new(&mut nm.width).range(4..=content::MAP_MAX));
                ui.label("×");
                ui.add(egui::DragValue::new(&mut nm.height).range(4..=content::MAP_MAX));
            });
            // past ROWS_MAX a side, chunk files it is
            let big = nm.width > content::ROWS_MAX || nm.height > content::ROWS_MAX;
            nm.chunked |= big;
            egui::ComboBox::from_id_salt("new-terrain").selected_text(nm.terrain.clone()).show_ui(ui, |ui| {
                for t in self.content.terrains.iter() {
                    ui.selectable_value(&mut nm.terrain, t.id.clone(), &t.name);
                }
            });
            ui.add_enabled(!big, egui::Checkbox::new(&mut nm.chunked, "Chunk files"))
                .on_hover_text(format!("Stored as {CHUNK} x {CHUNK} squares in data/maps/<id>/, for big maps: an edit touches few files"))
                .on_disabled_hover_text(format!("Past {} cells a side, a map is kept in chunk files", content::ROWS_MAX));
            let taken = self.content.maps.contains(&nm.id);
            if taken {
                warn(ui, "That id is taken.");
            } else if !nm.id.is_empty() && !slug_ok(&nm.id) {
                warn(ui, "Ids are lowercase letters, digits, _ and -.");
            }
            ui.horizontal(|ui| {
                create = ui.add_enabled(slug_ok(&nm.id) && !taken, egui::Button::new("Create")).clicked();
                cancel = ui.button("Cancel").clicked();
            });
        });
        if create {
            let name = if nm.name.is_empty() { nm.id.clone() } else { nm.name.clone() };
            self.map = WorldMap::new(&nm.id, &name, nm.width as usize, nm.height as usize, &nm.terrain);
            self.map.chunk = if nm.chunked { CHUNK } else { 0 };
            self.space = Space::Content;
            self.new_map = None;
            self.after_load();
            self.dirty = true;
            self.status = "New map: save it to keep it".into();
        } else if cancel {
            self.new_map = None;
        }
        ui.add_space(8.0);
    }

    fn ground_panel(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            let tab = if self.ramp.on { 1 } else if self.floorer.on { 2 } else if self.jump.on { 3 } else { 0 };
            let tabs = [
                (0, "Paint", "Paint terrain and levels", "uiGroundPaint"),
                (1, "Ramps", "Ramps down a level, along the top of a step in the ground", "uiGroundRamps"),
                (2, "Floors", "Flooring on the ground: a pavement, a plaza (a set of tiles laid to fit)", "uiGroundFloors"),
                (3, "Jumps", "Jumps between two cells on one level, over the cell between them", "uiGroundJumps"),
            ];
            for (k, name, about, key) in tabs {
                let r = ui.selectable_label(tab == k, name).on_hover_text(about);
                mark(key, &r);
                if r.clicked() {
                    self.ramp.on = k == 1;
                    self.floorer.on = k == 2;
                    self.jump.on = k == 3;
                    self.ramp.drag = None;
                    self.jump.first = None;
                }
            }
        });
        if self.ramp.on {
            self.ramp_panel(ui);
            return;
        }
        if self.jump.on {
            self.jump_panel(ui);
            return;
        }
        if self.floorer.on {
            self.floor_panel(ui);
            return;
        }
        self.terrain_list(ui);
        divider(ui, "Terrain details");
        self.growth_section(ui);
    }

    /// Whether the Ground tool paints (its Paint tab): its brush is pinned under the panel.
    fn painting(&self) -> bool {
        self.tool == Tool::Ground && !(self.ramp.on || self.floorer.on || self.jump.on)
    }

    /// The Paint tab's brush, in a box of its own pinned under the panel (the same for every
    /// terrain: how the painting's done, not what's painted): how wide it paints, whether it
    /// sets the level.
    fn brush_box(&mut self, ui: &mut egui::Ui) {
        fieldset(ui, "Brush", |ui| {
            form(ui, "brush", |ui| {
                ui.label("Size");
                let r = ui.add(egui::Slider::new(&mut self.brush, 0..=4).custom_formatter(|v, _| format!("{0}×{0}", v as i32 * 2 + 1))).on_hover_text("How many cells a dab paints");
                mark("uiBrush", &r);
                ui.end_row();
            });
            let to = if self.abyss { content::ABYSS } else { self.level };
            let (name, color) = level_text(to);
            let mut label = RichText::new(format!("Set the level to {}", name.trim_start_matches("level ")));
            if let Some(c) = color {
                label = label.color(c);
            }
            ui.add_enabled(!self.abyss, egui::Checkbox::new(&mut self.set_level, label)).on_hover_text("Painted cells rise or sink to the chosen level (below 0: the ocean floor); off: only the terrain changes");
            let r = ui.checkbox(&mut self.abyss, RichText::new("Paint the Abyss (reserved)").color(ABYSS_RED)).on_hover_text(ABYSS_ABOUT);
            mark("uiAbyss", &r);
            if self.abyss {
                hint(ui, ABYSS_ABOUT);
            }
            hint(ui, "Right-click picks a cell's terrain and level.");
        });
    }

    fn place_panel(&mut self, ui: &mut egui::Ui) {
        if let Some(id) = self.prop.clone() {
            section(ui, "Prop");
            let p = self.content.props.get(&id).cloned();
            ui.label(RichText::new(p.as_ref().map(|p| p.name.clone()).unwrap_or_else(|| id.clone())).strong());
            let about = match &p {
                Some(p) => {
                    let model = match &p.model {
                        Some(_) if self.models.contains_key(&id) => "its own model".to_string(),
                        Some(_) => "its own model (not loaded yet)".to_string(),
                        None => format!("a stand-in of {} shape{}", p.parts.len(), if p.parts.len() == 1 { "" } else { "s" }),
                    };
                    format!("{}×{} · {:.1} high · {model}", p.footprint[0], p.footprint[1], p.height)
                }
                None => "no such prop".into(),
            };
            hint(ui, &about);
            let along = p.as_ref().and_then(|p| p.ramp.as_ref()).map(|f| f.repeats());
            if let Some(repeats) = along {
                let how = if repeats { "copies of it side by side" } else { "stretched along it" };
                hint(ui, &format!("It lies along ramps: click one (or next to one) and it's laid on it from its foot to its top and end to end, {how}, turned up its way. One to a ramp; the Ground tool's Ramps tab makes them."));
            }
            ui.horizontal(|ui| {
                if along.is_none() {
                    ui.label(RichText::new(format!("Turned {:.0}°", self.turn)).size(11.5));
                }
                let export = ui.small_button("To Blender").on_hover_text("A .glb of it, standing at the origin");
                mark("uiExportProp", &export);
                if export.clicked() {
                    self.export_prop(&id);
                }
            });
        }
        section(ui, "Props");
        ui.add(egui::TextEdit::singleline(&mut self.prop_filter).hint_text("Filter").desired_width(f32::INFINITY));
        let f = self.prop_filter.to_lowercase();
        let mut last = String::new();
        let props: Vec<(String, String, String, [u8; 2])> = self.content.props.iter().map(|p| (p.id.clone(), p.name.clone(), p.category.clone(), p.footprint)).collect();
        for (id, name, category, fp) in props {
            if category == "character" || !f.is_empty() && !id.contains(&f) && !name.to_lowercase().contains(&f) && !category.contains(&f) {
                continue;
            }
            if category != last {
                ui.add_space(3.0);
                ui.label(RichText::new(category.replace('_', " ")).size(10.5).color(Color32::from_gray(130)));
                last = category.clone();
            }
            if ui.selectable_label(self.prop.as_deref() == Some(id.as_str()), format!("{name}  {}×{}", fp[0], fp[1])).clicked() {
                self.prop = Some(id);
            }
        }
        ui.add_space(4.0);
        hint(ui, &format!("Placed on level {}. Q/E turn it (Shift: by 90°); Shift places it off the grid. Every prop, by folder: Assets.", self.level));
    }

    fn trees_panel(&mut self, ui: &mut egui::Ui) {
        section(ui, "Tree areas");
        hint(ui, "Cells the player can't cross, filled with trees.");
        for i in 0..self.map.tree_areas.len() {
            let a = &self.map.tree_areas[i];
            let cells = self.map.area.iter().filter(|&&c| c as usize == i + 1).count();
            if ui.selectable_label(self.area == Some(i), format!("{} ({}) · {cells} cells", a.name, a.mark)).clicked() {
                self.area = Some(i);
            }
        }
        if ui.small_button("New area").clicked() {
            self.checkpoint();
            self.new_area();
        }
        section(ui, "Paint");
        ui.horizontal(|ui| {
            ui.radio_value(&mut self.remove_cells, false, "Add cells");
            ui.radio_value(&mut self.remove_cells, true, "Remove");
        });
        ui.add(egui::Slider::new(&mut self.brush, 0..=4).custom_formatter(|v, _| format!("{0}×{0}", v as i32 * 2 + 1)));
        hint(ui, "Alt: the other way. Painting with no area picked makes one.");
        let Some(i) = self.area.filter(|&i| i < self.map.tree_areas.len()) else { return };
        section(ui, "Area");
        let before = self.map.tree_areas[i].clone();
        let tree_props: Vec<(String, String)> = self.content.props.iter().filter(|p| matches!(p.category.as_str(), "tree" | "flora")).map(|p| (p.id.clone(), p.name.clone())).collect();
        let mut remove = false;
        {
            let a = &mut self.map.tree_areas[i];
            ui.horizontal(|ui| {
                ui.label("Name");
                ui.add(egui::TextEdit::singleline(&mut a.name).desired_width(f32::INFINITY));
            });
            ui.label(RichText::new("Trees").size(11.5));
            for (id, name) in &tree_props {
                let mut on = a.trees.contains(id);
                if ui.checkbox(&mut on, name).changed() {
                    if on {
                        a.trees.push(id.clone());
                    } else {
                        a.trees.retain(|t| t != id);
                    }
                }
            }
            ui.add(egui::Slider::new(&mut a.spacing, 0.6..=3.0).text("spacing").suffix(" cells")).on_hover_text("The least distance between two trunks inside it; trees keep the room their crowns take too");
            let (mut lo, mut hi) = (a.height[0], a.height[1]);
            ui.add(egui::Slider::new(&mut lo, 0.5..=1.6).text("smallest"));
            ui.add(egui::Slider::new(&mut hi, 0.5..=1.6).text("tallest"));
            a.height = [lo.min(hi), hi.max(lo)];
            ui.add(egui::Slider::new(&mut a.density, 0.0..=1.0).text("density"));
            ui.checkbox(&mut a.solid_edge, "Trees all along the edge").on_hover_text("As close as their crowns let them, so the edge reads as a wall");
            ui.horizontal(|ui| {
                ui.label("Seed");
                ui.add(egui::DragValue::new(&mut a.seed));
                if ui.small_button("Reroll").clicked() {
                    a.seed = (crate::platform::now_ms() as u32).wrapping_mul(2654435761) % 100_000;
                }
            });
            if ui.small_button("Remove this area").clicked() {
                remove = true;
            }
        }
        if self.map.tree_areas[i] != before {
            // one undo step per edit of the settings
            let after = self.map.tree_areas[i].clone();
            self.map.tree_areas[i] = before;
            if self.undo.last().map(|m| m.tree_areas.get(i) != Some(&self.map.tree_areas[i])).unwrap_or(true) {
                self.checkpoint();
            }
            self.map.tree_areas[i] = after;
            self.dirty = true;
            self.need_trees = true;
        }
        if remove {
            self.checkpoint();
            self.map.remove_area(i);
            self.area = None;
            self.need_trees = true;
        }
    }

    /// The right panel: the selected building or prop, else the map itself.
    fn inspector(&mut self, ui: &mut egui::Ui) {
        // its sliders as wide as there's room for (their value and words beside them)
        ui.spacing_mut().slider_width = (ui.available_width() - 120.0).clamp(60.0, 200.0);
        crate::platform::set_hook("tweak", if self.tweak { "1" } else { "" });
        ui.add_space(6.0);
        if self.tool == Tool::Events && self.event_inspector(ui) {
            return;
        }
        if let Some(i) = self.selected_building.filter(|&i| i < self.map.buildings.len()) {
            self.building_inspector(ui, i);
            return;
        }
        let Some(i) = self.selected.filter(|&i| i < self.map.props.len()) else {
            self.map_inspector(ui);
            return;
        };
        let prop = self.content.props.get(&self.map.props[i].prop).cloned();
        let name = prop.as_ref().map(|p| p.name.clone()).unwrap_or_else(|| self.map.props[i].prop.clone());
        ui.label(RichText::new(name).size(16.0).strong());
        if let Some(p) = &prop {
            hint(ui, &format!("{} · {}×{} cells · {:.1} high", p.category.replace('_', " "), p.footprint[0], p.footprint[1], p.height));
        }
        let before = self.map.props[i].clone();
        let mut delete = false;
        let mut template = false;
        let room = self.prop_room(i);
        let mut tweak = self.tweak;
        let along = self.along(i).map(|r| self.map.ramps[r].clone());
        {
            let p = &mut self.map.props[i];
            section(ui, "Placed");
            let (w, d) = prop.as_ref().map(|q| p.turned(q.footprint)).unwrap_or((1, 1));
            let (x0, z0) = ((p.at[0] - w as f64 / 2.0).round() as i32, (p.at[1] - d as f64 / 2.0).round() as i32);
            if let Some(r) = &along {
                // along a ramp: where the ramp is, as it goes
                ui.label(RichText::new(format!("Along the ramp at {}, {} · level {}", r.at[0], r.at[1], p.level)).monospace().size(12.0));
                hint(ui, &format!("Laid on its {} cell{} from its foot to its top, turned up its way: drag it onto another ramp to move it.", r.length(), if r.length() == 1 { "" } else { "s" }));
            } else {
                // where it is: only a drag on the map moves it
                ui.label(RichText::new(format!("At {:.2}, {:.2} · level {}", p.at[0] + p.offset[0], p.at[1] + p.offset[1], p.level)).monospace().size(12.0));
                hint(ui, &format!("On {} cell{} from {x0}, {z0}: drag it on the map to move it to others.", w as u16 * d as u16, if w as u16 * d as u16 == 1 { "" } else { "s" }));
                ui.add(egui::Slider::new(&mut p.turn, 0.0..=360.0).step_by(15.0).text("turn").suffix("°"));
                let scalable = prop.as_ref().map(|q| q.scalable()).unwrap_or(false);
                ui.add_enabled(scalable, egui::Slider::new(&mut p.scale, 0.25..=1.0).text("scale")).on_disabled_hover_text("Trees and flora keep their size, and what lies along ramps fits them");
            }
            // a container: the one item in it (picked up on foot), never a droppable one (one
            // held stays shown as it is, a word saying what's wrong)
            if prop.as_ref().is_some_and(|q| q.category == "container") {
                let items: Vec<(String, String)> = self.content.items.iter().filter(|it| !it.droppable()).map(|it| (it.id.clone(), it.name.clone())).collect();
                crate::platform::set_hook("holdable", &items.iter().map(|(id, _)| id.as_str()).collect::<Vec<_>>().join(","));
                let dropped = p.item.as_ref().and_then(|id| self.content.items.get(id)).filter(|it| it.droppable()).map(|it| it.name.clone());
                ui.horizontal(|ui| {
                    ui.label("Holds");
                    let shown = match (&p.item, &dropped) {
                        (_, Some(name)) => name.clone(),
                        (Some(id), None) => items.iter().find(|(i, _)| i == id).map_or(id.clone(), |(_, n)| n.clone()),
                        (None, None) => "(nothing yet)".into(),
                    };
                    let r = egui::ComboBox::from_id_salt(("placed-item", i)).selected_text(shown).width(160.0).show_ui(ui, |ui| {
                        for (id, name) in &items {
                            if ui.selectable_label(p.item.as_deref() == Some(id.as_str()), name).on_hover_text(id).clicked() {
                                p.item = Some(id.clone());
                            }
                        }
                    });
                    mark("uiPlacedItem", &r.response);
                });
                if p.item.is_none() {
                    warn(ui, "A container holds one item, always: pick it");
                } else if let Some(name) = &dropped {
                    crate::platform::set_hook("holdsdropped", p.item.as_deref().unwrap_or_default());
                    warn(ui, &format!("{name} is droppable: creatures drop it, containers hold gatherable items. Pick another"));
                } else {
                    hint(ui, "Picked up on foot (A in front of it), once: the save remembers it emptied.");
                }
            }
            let r = ui
                .add_enabled(room.is_some(), egui::Button::new(if tweak { "Tweak: on" } else { "Tweak" }).selected(tweak))
                .on_hover_text("Move it within its cells: drag it on the map, or x and z here")
                .on_disabled_hover_text("It fills its cells: nothing to tweak");
            mark("uiTweak", &r);
            if r.clicked() {
                tweak = !tweak;
            }
            match room {
                Some((lo, hi)) if tweak => {
                    for (k, label) in [(0, "x"), (1, "z")] {
                        if hi[k] - lo[k] > 0.02 {
                            let r = ui.add(egui::Slider::new(&mut p.offset[k], lo[k]..=hi[k]).text(label).fixed_decimals(2));
                            mark(&format!("uiOffset{}", label.to_uppercase()), &r);
                        }
                    }
                    hint(ui, "Where it stands within its cells: drag it on the map, or x and z. Tweak again to stop.");
                }
                Some(_) => hint(ui, &format!("Within its cells: {:+.2}, {:+.2}.", p.offset[0], p.offset[1])),
                None => hint(ui, "It fills its cells."),
            }
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                if ui.button("Delete").on_hover_text("Delete").clicked() {
                    delete = true;
                }
                let t = ui.button("Make a template").on_hover_text("This prop as it is, to put down again anywhere (Select's Templates)");
                mark("uiTemplateProp", &t);
                if t.clicked() {
                    template = true;
                }
            });
        }
        self.tweak = tweak && room.is_some();
        if self.map.props[i] != before {
            let after = self.map.props[i].clone();
            self.map.props[i] = before.clone();
            if self.undo.last().map(|m| m.props.get(i) != Some(&self.map.props[i])).unwrap_or(true) {
                self.checkpoint();
            }
            self.map.props[i] = after;
            if self.map.props[i].turn != before.turn || self.map.props[i].scale != before.scale {
                self.reseat(i);
            }
            self.dirty = true;
            self.need_props = true;
        }
        if template {
            self.template_of_prop(i);
        }
        if delete {
            self.delete_selected();
            return;
        }
        // the prop's record itself: what it is and does, its light, its sound, Blender
        let id = self.map.props[i].prop.clone();
        self.prop_settings(ui, &id);
    }

    /// The map's own settings and what's on it, when nothing is selected.
    fn map_inspector(&mut self, ui: &mut egui::Ui) {
        ui.label(RichText::new(self.map.name.clone()).size(16.0).strong());
        let map_id = self.map.id.clone();
        ui.horizontal(|ui| {
            badge(ui, self.space);
            self.change_mark(ui, "maps", &map_id, "");
            hint(ui, &format!("{} · {}×{} cells", self.map.id, self.map.width, self.map.height));
        });
        // reviewing: what the pull request does to this map, in a line each
        if let Some(r) = self.reviewing() {
            let changes = r.changed("maps", &map_id, "");
            if !changes.is_empty() {
                for c in changes {
                    hint(ui, &format!("In the pull request, {} {}: {}", c.kind.word(), c.path, c.detail));
                }
            } else if let Some(kind) = r.record_kind("maps", &map_id) {
                hint(ui, &format!("In the pull request: {}", kind.word()));
            }
        }
        section_with(ui, "Map", self.review_changes_in("maps", &map_id, &["name", "width", "height", "terrain", "levels", "squares"]));
        ui.horizontal(|ui| {
            ui.label("Name");
            if ui.add(egui::TextEdit::singleline(&mut self.map.name).desired_width(f32::INFINITY)).changed() {
                self.dirty = true;
            }
        });
        ui.horizontal(|ui| {
            ui.label("Size");
            ui.add(egui::DragValue::new(&mut self.width_edit).range(4..=content::MAP_MAX));
            ui.label("×");
            ui.add(egui::DragValue::new(&mut self.height_edit).range(4..=content::MAP_MAX));
            let same = self.width_edit as usize == self.map.width && self.height_edit as usize == self.map.height;
            if ui.add_enabled(!same, egui::Button::new("Apply").small()).on_hover_text("New cells get the terrain picked in Ground").clicked() {
                self.checkpoint();
                let fill = self.terrain.clone();
                self.map.resize(self.width_edit as usize, self.height_edit as usize, &fill);
                self.map.prune_openings(&self.content);
                // past ROWS_MAX a side, chunk files it is
                if self.map.chunk == 0 && (self.map.width > content::ROWS_MAX as usize || self.map.height > content::ROWS_MAX as usize) {
                    self.map.chunk = CHUNK;
                    self.status = format!("Past {} cells a side, the map is kept in chunk files now", content::ROWS_MAX);
                }
                self.everything_changed();
            }
        });
        section_with(ui, "Storage", self.review_changes("maps", &map_id, "chunk"));
        let big = self.map.width > content::ROWS_MAX as usize || self.map.height > content::ROWS_MAX as usize;
        let mut chunked = self.map.chunk > 0;
        if ui
            .add_enabled(!big || !chunked, egui::Checkbox::new(&mut chunked, format!("Chunk files ({CHUNK} × {CHUNK})")))
            .on_hover_text("The cells in data/maps/<id>/<x>_<z>.json squares, with numbers for levels and no limit on terrains: an edit touches few files. Off: rows of characters in the record.")
            .on_disabled_hover_text(format!("Past {} cells a side, a map is kept in chunk files", content::ROWS_MAX))
            .changed()
        {
            self.map.chunk = if chunked { CHUNK } else { 0 };
            self.dirty = true;
        }
        if chunked {
            let n = CHUNK as i32;
            hint(ui, &format!("{} × {} squares", (self.map.width as i32 + n - 1) / n, (self.map.height as i32 + n - 1) / n));
        }
        section(ui, "On it");
        let m = &self.map;
        let rows = [
            ("props", m.props.len()),
            ("buildings", m.buildings.len()),
            ("tree areas", m.tree_areas.len()),
            ("zones", m.zones.len()),
            ("links", m.links.len()),
        ];
        for (what, n) in rows {
            ui.label(RichText::new(format!("{n} {what}")).size(12.5));
        }
        self.start_section(ui);
        section(ui, "Blender");
        let export = ui.button("The map to Blender").on_hover_text("The whole map as a .glb: ground, props, trees and buildings as separate objects");
        mark("uiExportMap", &export);
        if export.clicked() {
            self.export_map();
        }
        ui.add_space(6.0);
        hint(ui, "Select a prop or a building to see it here.");
    }

    fn keys(&mut self, ctx: &egui::Context) {
        // a line being drawn over a request's picture (its bones, its outlines) has Escape and Backspace;
        // the VFX canvas focused has Delete, Ctrl+Z and the rest
        if ctx.egui_wants_keyboard_input() || self.requests.drawing_on_picture() || self.welcome || self.vfx_edit.canvas_focused(ctx) {
            return;
        }
        let (mods, keys) = ctx.input(|i| (i.modifiers, i.keys_down.clone()));
        let pressed = |k: egui::Key| ctx.input(|i| i.key_pressed(k));
        if mods.command && pressed(egui::Key::Z) {
            if mods.shift { self.redo() } else { self.undo() }
            return;
        }
        if mods.command && pressed(egui::Key::Y) {
            self.redo();
            return;
        }
        if mods.command && pressed(egui::Key::S) {
            self.save();
            return;
        }
        for (k, t) in DIGITS {
            if pressed(k) {
                self.tool = t;
            }
        }
        if pressed(egui::Key::PageUp) || pressed(egui::Key::Plus) || pressed(egui::Key::Equals) {
            self.level = self.step_level(true);
        }
        if pressed(egui::Key::PageDown) || pressed(egui::Key::Minus) {
            self.level = self.step_level(false);
        }
        if pressed(egui::Key::G) {
            self.grid = !self.grid;
        }
        if pressed(egui::Key::Enter) && self.tool == Tool::Strokes && !self.strokes.drawing.is_empty() {
            self.finish_stroke();
        }
        if pressed(egui::Key::Home) {
            self.recentre();
        }
        if pressed(egui::Key::Escape) {
            if self.start_pick.on {
                self.start_pick = Default::default();
                self.status = "Where new games start: as it was".into();
            } else if self.tpl.capturing {
                self.tpl.capturing = false;
                self.tpl.drag = None;
            } else if self.evt.placing.is_some() {
                self.evt.placing = None;
                self.evt.drag = None;
            } else if self.walker.is_some() {
                self.stop_walk();
            } else if self.tool == Tool::Strokes && self.strokes_escape() {
            } else if let Some(d) = self.draft.as_mut().filter(|d| d.sel.is_some()) {
                d.sel = None;
            } else if self.tool == Tool::Ground && self.ramp.on && (self.ramp.selected.is_some() || self.ramp.drag.is_some()) {
                self.ramp.selected = None;
                self.ramp.drag = None;
            } else if self.tool == Tool::Ground && self.jump.on && (self.jump.first.is_some() || self.jump.selected.is_some()) {
                // the first end let go of, then the jump picked
                if self.jump.first.take().is_none() {
                    self.jump.selected = None;
                }
            } else if self.tool == Tool::Effects && self.vfx_place.sel.is_some() {
                self.vfx_place.sel = None;
            } else if self.on_blocks() && self.blocks.gesture.is_some() {
                // the gesture under way dropped: nothing was changed yet
                self.blocks.gesture = None;
                self.status = "Blocks: dropped, nothing changed".into();
            } else if self.tool == Tool::Build && self.stroke && self.blocks.place == blocks::BuildPlace::Openings {
                // a door or window being put or dragged: dropped, nothing changed yet
                (self.blocks.opening.drag, self.blocks.opening.aim, self.stroke) = (None, None, false);
                self.status = "Doors and windows: dropped, nothing changed".into();
            } else if self.tool == Tool::Build && self.draft.is_none() && !self.stroke {
                // out of the build mode, when no gesture is under way
                self.tool = Tool::Select;
            } else {
                self.selected = None;
            }
        }
        if pressed(egui::Key::Delete) || pressed(egui::Key::Backspace) {
            if self.tool == Tool::Build && self.draft.is_some() {
                self.build_keys(0.0, true);
            } else if self.tool == Tool::Strokes && self.strokes.edit {
                self.delete_stroke();
            } else if self.tool == Tool::Strokes {
                // Backspace while drawing: the last point taken back
                self.strokes.drawing.pop();
            } else if let (Tool::Ground, true, Some(i)) = (self.tool, self.ramp.on, self.ramp.selected) {
                self.remove_ramp(i);
            } else if let (Tool::Ground, true, Some(i)) = (self.tool, self.jump.on, self.jump.selected) {
                self.remove_jump(i);
            } else if self.tool == Tool::Effects {
                if let Some(i) = self.vfx_place.sel {
                    self.delete_vfx(i);
                }
            } else if let Some(i) = self.selected_building.take() {
                self.delete_building(i);
            } else {
                self.delete_selected();
            }
        }
        let step = if mods.shift { 90.0 } else { 15.0 };
        for (k, dir) in [(egui::Key::Q, -1.0), (egui::Key::E, 1.0)] {
            if pressed(k) {
                if self.tool == Tool::Build && self.draft.is_some() {
                    self.build_keys(dir * step, false);
                } else if let Some(i) = self.selected_building {
                    // a quarter back is three quarters forward
                    self.turn_building(i, if dir > 0.0 { 1 } else { 3 });
                } else if self.tool == Tool::Place {
                    self.turn = (self.turn + dir * step).rem_euclid(360.0);
                } else {
                    self.turn_selected(dir * step);
                }
            }
        }
        // arrows pan (they walk, while walking)
        if self.walker.is_some() {
            return;
        }
        // the Build toolbar's letters: never while walking (they're the stand-in's, and the
        // game's buttons)
        self.toolbar_keys(pressed);
        let (right, forward) = self.cam.ground_axes();
        let speed = self.cam.distance * 0.02;
        for (k, d) in [(egui::Key::ArrowLeft, -right), (egui::Key::ArrowRight, right), (egui::Key::ArrowUp, forward), (egui::Key::ArrowDown, -forward)] {
            if keys.contains(&k) {
                self.cam.target += d * speed;
            }
        }
    }

    fn view_input(&mut self, ui: &egui::Ui, response: &egui::Response) {
        let (pointer, scroll, mods, delta, primary_pressed, primary_down, primary_released, secondary_clicked) = ui.input(|i| {
            (
                i.pointer.hover_pos(),
                i.smooth_scroll_delta.y,
                i.modifiers,
                i.pointer.delta(),
                i.pointer.button_pressed(PointerButton::Primary),
                i.pointer.primary_down(),
                i.pointer.button_released(PointerButton::Primary),
                i.pointer.button_clicked(PointerButton::Secondary),
            )
        });
        // a template (or a prop) dragged in from a list
        let carried = egui::DragAndDrop::payload::<String>(ui.ctx());
        let dropping = carried.is_some() && response.contains_pointer();
        let hovered = response.hovered() || response.dragged() || dropping;
        // the view (with Ctrl the wheel steps the level instead: egui makes it a zoom, so
        // `scroll` has none of it, and it's read from the wheel's own events)
        if response.hovered() && scroll != 0.0 {
            self.cam.distance = (self.cam.distance * (-scroll * 0.0015).exp()).clamp(5.0, 220.0);
        }
        if response.hovered() {
            let wheel: Vec<(egui::MouseWheelUnit, f32)> = ui.input(|i| {
                i.events
                    .iter()
                    .filter_map(|e| match e {
                        egui::Event::MouseWheel { unit, delta, modifiers, .. } if modifiers.command => Some((*unit, delta.y)),
                        _ => None,
                    })
                    .collect()
            });
            for (unit, dy) in wheel {
                self.wheel_level(unit, dy);
            }
        }
        if response.dragged_by(PointerButton::Secondary) {
            let (right, forward) = self.cam.ground_axes();
            let k = self.cam.distance * 0.0016;
            self.cam.target += (-right * delta.x + forward * delta.y) * k;
        }
        if response.dragged_by(PointerButton::Middle) {
            self.cam.yaw = (self.cam.yaw - delta.x * 0.3).rem_euclid(360.0);
            self.cam.pitch = (self.cam.pitch + delta.y * 0.2).clamp(15.0, 89.0);
        }
        // the Dig tool's outline goes once it's left
        if self.tool != Tool::Dig {
            self.dig.hit = None;
        }
        if !self.on_blocks() || !hovered {
            self.blocks.hit = None;
        }
        if self.tool != Tool::Effects || !hovered {
            self.vfx_place.left();
        }
        // what's under the pointer
        self.plane_hit = None;
        self.ground_hit = None;
        self.ramp.dug = None;
        let ray = if hovered { pointer.and_then(|p| self.ray(p)) } else { None };
        if let Some((o, d)) = ray {
            self.plane_hit = Self::plane(o, d, self.level as f32 * self.level_height);
            // a stroke raising or sinking cells goes by the ground as it was when it began (the
            // undo step it made): the cells it's moved aren't what the pointer is over
            let moving = self.stroke && self.tool == Tool::Ground && (self.set_level || self.abyss) && !self.ramp.on;
            let was = if moving { self.undo.last().unwrap_or(&self.map) } else { &self.map };
            self.ground_hit = Self::ground(was, self.level_height, o, d);
        }
        // the cell under the pointer (the checks): x, z and its level
        let under = self.ground_hit.and_then(|(x, z)| self.map.level_at(x, z).map(|l| format!("{x},{z},{l}")));
        crate::platform::set_hook("groundcell", &under.unwrap_or_default());
        self.last_ray = ray;
        // a double-click on a map around this one: that one is edited now
        if response.double_clicked() && self.ground_hit.is_none() {
            if let Some(id) = self.plane_hit.and_then(|p| self.around_at(p)).map(str::to_string) {
                if self.dirty {
                    self.status = format!("Save {} first, then open {id}", self.map.id);
                } else {
                    self.step_into(&id);
                }
            }
        }
        if let Some(released) = response.dnd_release_payload::<String>() {
            self.drop_on_map(&released);
        } else if let (true, Some(p)) = (dropping, carried.as_ref()) {
            self.drag_over(p);
        } else {
            self.tpl.ghost = None;
            if self.start_pick.on {
                // where new games start, picked on the map: the pointer does nothing else
                self.start_input(primary_pressed && response.hovered(), primary_released);
            } else if let Some((origin, dir)) = ray {
                if self.tl.fx_edit.is_some() {
                    // an FX's mesh dragged on the map
                    self.fx_view_input(origin, dir, primary_down && response.dragged());
                } else {
                    self.tool_input(origin, dir, response, mods, primary_pressed, primary_down, primary_released, secondary_clicked);
                }
            }
        }
        // Doors and windows without the pointer this frame (off the view, another tool or place):
        // no ghost left aiming, and what the status line was told taken back
        self.openings_unseen();
        if primary_released {
            if self.floorer.painting {
                self.floor_stroke_ends();
            }
            if self.stroke && self.tool == Tool::Dig {
                self.dig_stroke_ends();
            }
            // the blocks' gesture is done as it's let go (an old-style footprint's stroke is
            // the draft's); one left by a tool picked meanwhile goes undone
            if self.stroke && self.on_blocks() {
                self.blocks_stroke_ends();
            }
            if self.stroke && self.tool == Tool::Build && self.draft.is_none() && self.blocks.place == blocks::BuildPlace::Openings {
                self.openings_stroke_ends();
            }
            (self.blocks.gesture, self.blocks.alt, self.blocks.opening.drag, self.blocks.opening.erase) = (None, false, None, None);
            if self.stroke && self.tool == Tool::Ground {
                self.ground_stroke_ends();
            }
            if self.tool == Tool::Strokes {
                self.strokes_released();
            }
            if self.stroke && self.stroke_ground {
                self.need_ground = true;
            }
            self.stroke = false;
            self.stroke_ground = false;
            self.last_cell = None;
            self.grab = None;
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn tool_input(&mut self, origin: Vec3, dir: Vec3, response: &egui::Response, mods: egui::Modifiers, primary_pressed: bool, primary_down: bool, primary_released: bool, secondary_clicked: bool) {
        match self.tool {
            Tool::Ground => {
                if secondary_clicked {
                    if let Some((x, z)) = self.ground_hit {
                        self.terrain = self.map.terrain_at(x, z).unwrap_or("grass").to_string();
                        match self.map.level_at(x, z).unwrap_or(0) {
                            content::ABYSS => self.abyss = true,
                            l => (self.level, self.abyss) = (l, false),
                        }
                    }
                }
                if self.ramp.on {
                    self.ramp.dug = self.dug_under(origin, dir);
                    self.ramp_input(response.hovered(), primary_pressed, primary_released);
                    return;
                }
                if self.floorer.on {
                    self.floor_input(response.hovered(), primary_pressed, primary_down);
                    return;
                }
                if self.jump.on {
                    self.jump_input(response.hovered(), primary_pressed);
                    return;
                }
                // a stroke starts on the map (not on a map around it), on the cell under the
                // pointer as it stands, whatever level it's to rise or sink to
                let on_map = self.ground_hit.is_some_and(|c| self.map.inside(c.0, c.1));
                if primary_pressed && response.hovered() && on_map {
                    self.checkpoint();
                    self.stroke = true;
                }
                if self.stroke && primary_down {
                    if let Some(c) = self.ground_hit {
                        for c in self.line_to(c) {
                            if self.map.inside(c.0, c.1) {
                                self.paint_ground(c);
                            }
                        }
                    }
                }
            }
            Tool::Trees => {
                if primary_pressed && response.hovered() && self.ground_hit.is_some() {
                    self.checkpoint();
                    self.stroke = true;
                }
                if self.stroke && primary_down {
                    if let Some(c) = self.ground_hit {
                        for c in self.line_to(c) {
                            self.paint_area(c, self.remove_cells != mods.alt);
                        }
                    }
                }
            }
            Tool::Place => {
                // what lies along ramps goes onto the one under the pointer, fitted to it
                let along = self.prop.clone().filter(|id| self.content.props.get(id).is_some_and(|q| q.ramp.is_some()));
                if let (Some(id), true) = (along, primary_pressed && response.hovered()) {
                    self.place_along(&id);
                } else if primary_pressed && response.hovered() {
                    if let (Some(prop), Some(p)) = (self.prop.clone(), self.plane_hit) {
                        let at = self.snap(&prop, self.turn, p);
                        // Shift: where the pointer is within its cells, as far as it leaves room
                        let offset = match (mods.shift, self.content.props.get(&prop)) {
                            (true, Some(q)) => {
                                let (lo, hi) = world::mesh::offset_room(q, &self.models, self.turn as f64, 1.0);
                                [((p.x as f64 - at[0]).clamp(lo[0], hi[0]) * 100.0).round() / 100.0, ((p.z as f64 - at[1]).clamp(lo[1], hi[1]) * 100.0).round() / 100.0]
                            }
                            _ => [0.0, 0.0],
                        };
                        let placed = Placed { prop: prop.clone(), at, level: self.level, turn: self.turn as f64, scale: 1.0, offset, item: None };
                        let cells = rooms::cells_of(self, &placed);
                        let clash = rooms::clash(self, &prop, &cells, &rooms::ground_items(self, self.level, None));
                        if let Some(other) = clash {
                            self.status = format!("No room: {other} is there, and one of them doesn't stack");
                        } else if at[0] >= 0.0 && at[1] >= 0.0 && at[0] <= self.map.width as f64 && at[1] <= self.map.height as f64 {
                            self.checkpoint();
                            self.map.props.push(placed);
                            self.selected = Some(self.map.props.len() - 1);
                            self.need_props = true;
                        }
                    }
                }
            }
            Tool::Build if self.draft.is_some() => {
                self.build_view(origin, dir, mods.alt, primary_pressed && response.hovered(), primary_down, primary_released, response.hovered());
            }
            Tool::Build => {
                if primary_pressed && response.hovered() {
                    // Alt held as a stroke begins: Walls pins (or unpins) instead of adding
                    self.blocks.alt = mods.alt;
                }
                if self.on_blocks() {
                    self.blocks_input(origin, dir, response.hovered(), primary_pressed, primary_down);
                } else if self.blocks.place == blocks::BuildPlace::Openings {
                    self.openings_input(origin, dir, response.hovered(), primary_pressed, mods.shift);
                } else if self.blocks.place == blocks::BuildPlace::Floor {
                    self.floor_input(response.hovered(), primary_pressed, primary_down);
                } else if self.blocks.place == blocks::BuildPlace::Roof {
                    // the face under the pointer, for the Roof ghost
                    self.blocks.hit = blocks::pick(&self.map, self.level_height, origin, dir).filter(|h| response.hovered() && self.map.inside(h.at.0, h.at.1));
                    if primary_pressed && response.hovered() {
                        self.roof_click(origin, dir, mods.shift);
                    }
                }
            }
            Tool::Zones => {
                self.zones_view(mods.alt, primary_pressed && response.hovered(), primary_down, primary_released, response.hovered());
            }
            Tool::Events => {
                self.events_view(primary_pressed && response.hovered(), primary_down, primary_released, response.hovered(), secondary_clicked);
            }
            Tool::Dig => {
                self.dig_input(origin, dir, response.hovered(), primary_pressed, primary_down);
            }
            Tool::Strokes => {
                self.strokes_input(origin, dir, response.hovered(), primary_pressed, response.double_clicked());
            }
            Tool::Effects => {
                // the ground point under the pointer, on its cell's level
                let p = self.ground_hit.and_then(|(x, z)| Self::plane(origin, dir, self.cell_y(x, z))).map(|p| [p.x as f64, p.z as f64]);
                self.vfx_place_view(p, primary_pressed && response.hovered(), primary_down, primary_released);
            }
            Tool::Select if self.tpl.capturing => {
                self.capture_view(primary_pressed && response.hovered(), primary_down, primary_released);
            }
            Tool::Select => {
                if primary_pressed && response.hovered() {
                    let prop = self.pick_prop(origin, dir);
                    let house = self.pick_building(origin, dir);
                    let nearer = match (prop, house) {
                        (Some((tp, _)), Some((tb, _))) => tb < tp,
                        (None, Some(_)) => true,
                        _ => false,
                    };
                    let was = (self.selected, self.selected_building);
                    self.selected = if nearer { None } else { prop.map(|(_, i)| i) };
                    self.selected_building = if nearer { house.map(|(_, i)| i) } else { None };
                    if (self.selected, self.selected_building) != was {
                        self.tweak = false;
                    }
                    self.building_grab = None;
                    if let Some(i) = self.selected_building {
                        let b = &self.map.buildings[i];
                        if let Some(hit) = Self::plane(origin, dir, b.level as f32 * self.level_height) {
                            self.building_grab = Some(Vec2::new(hit.x - b.at[0] as f32, hit.z - b.at[1] as f32));
                        }
                    }
                    if let Some(i) = self.selected {
                        let p = &self.map.props[i];
                        let pos = p.pos();
                        let y = p.level as f32 * self.level_height;
                        if let Some(hit) = Self::plane(origin, dir, y) {
                            self.grab = Some(Vec2::new(hit.x - pos[0] as f32, hit.z - pos[1] as f32));
                        }
                    }
                }
                // a building moves to other cells, where nothing else is
                if let (Some(i), Some(grab), true) = (self.selected_building, self.building_grab, primary_down && response.dragged()) {
                    let level = self.map.buildings[i].level;
                    if let Some(hit) = Self::plane(origin, dir, level as f32 * self.level_height) {
                        let at = [(hit.x - grab.x).round() as i32, (hit.z - grab.y).round() as i32];
                        if at != self.map.buildings[i].at {
                            // (what undo goes back to: the map before the drag's first step)
                            let before = (!self.stroke).then(|| {
                                make_room(&self.map);
                                self.map.clone()
                            });
                            if let (true, Some(before)) = (self.move_building(i, at), before) {
                                self.undo.push(before);
                                self.redo.clear();
                                self.dirty = true;
                                self.stroke = true;
                            }
                        }
                    }
                }
                if let (Some(i), true, true) = (self.selected_building, primary_released, self.stroke) {
                    self.building_moved(i);
                }
                // a prop moves to other cells, where there's room; tweaked, within its own; one
                // along a ramp, onto another ramp
                let dragged = self.selected.filter(|_| self.grab.is_some() && primary_down && response.dragged());
                if let Some(i) = dragged.filter(|&i| self.along(i).is_some()) {
                    self.drag_along(i);
                } else if let (Some(i), Some(grab), true) = (self.selected, self.grab, primary_down && response.dragged()) {
                    let p = self.map.props[i].clone();
                    if let Some(hit) = Self::plane(origin, dir, p.level as f32 * self.level_height) {
                        // where its centre (on its cells) would go
                        let want = Vec3::new(hit.x - grab.x - p.offset[0] as f32, 0.0, hit.z - grab.y - p.offset[1] as f32);
                        let moved = if self.tweak {
                            self.prop_room(i).map(|(lo, hi)| {
                                let offset = [((want.x as f64 - p.at[0]).clamp(lo[0], hi[0]) * 100.0).round() / 100.0, ((want.z as f64 - p.at[1]).clamp(lo[1], hi[1]) * 100.0).round() / 100.0];
                                Placed { offset, ..p.clone() }
                            })
                        } else {
                            let at = self.snap(&p.prop, p.turn as f32, want);
                            let q = Placed { at, ..p.clone() };
                            let cells = rooms::cells_of(self, &q);
                            let on_map = cells.iter().all(|&(x, z)| self.map.inside(x, z));
                            match rooms::clash(self, &p.prop, &cells, &rooms::ground_items(self, p.level, Some(i))) {
                                _ if at == p.at || !on_map => None,
                                Some(other) => {
                                    self.status = format!("No room: {other} is there, and one of them doesn't stack");
                                    None
                                }
                                None => Some(q),
                            }
                        };
                        if let Some(q) = moved.filter(|q| *q != p) {
                            if !self.stroke {
                                self.checkpoint();
                                self.stroke = true;
                            }
                            self.map.props[i] = q;
                            self.need_props = true;
                        }
                    }
                }
            }
        }
    }

    fn frame(&mut self, now: f64, rect: egui::Rect) -> Frame {
        let aspect = rect.width() / rect.height().max(1.0);
        self.view_proj = self.cam.view_proj(aspect);
        // the particle systems the camera sees, and their lights (kept to their budget beside
        // the lamps below)
        let drawn = self.vfx_drawn();
        self.vfx_lights = drawn.lights;
        let particles = drawn.batches;
        let gpu_particles = drawn.gpu;
        let radius = (self.cam.distance * 0.9).max(16.0);
        // the sun's shadow cast by all up to the world's top, and a roof's few levels over it
        let top = (self.max_level as f32 + 4.0) * self.level_height;
        let (mut light, tint) = lighting_at(self.hours, None, self.cam.target, radius, top);
        let mut billboards = vec![];
        let mut shapes = vec![];
        let mut overlays = vec![];
        let lh = self.level_height;
        // the lamps: lit by night (or always, with Lamps on), the nearest to the camera
        // first; each glows where it sits
        let on = if self.lamps { 1.0 } else { crate::stage::lamps_at(self.hours) };
        let mut glows = vec![];
        // the map's own: the nearest of them (a big map has thousands)
        let target = self.cam.target;
        let placed = self.placed_lights.get_or_insert_with(|| {
            let t = crate::platform::now_ms();
            let lights = world::lights::lights(&self.map, &self.content, lh);
            stream::cost("lights", t);
            lights
        });
        let mut near: Vec<(f32, &world::lights::PlacedLight)> = placed.iter().filter(|l| !l.light.night || on > 0.0).map(|l| (l.pos.distance(target), l)).collect();
        if near.len() > MAX_LIGHTS {
            near.select_nth_unstable_by(MAX_LIGHTS, |a, b| a.0.total_cmp(&b.0));
            near.truncate(MAX_LIGHTS);
        }
        let mut all: Vec<world::lights::PlacedLight> = near.into_iter().map(|(_, l)| l.clone()).collect();
        all.extend(self.around_lights());
        if self.creatures_on {
            all.extend(self.creature_lights());
        }
        let lamps: Vec<(f32, world::lights::PlacedLight)> = all
            .into_iter()
            .filter(|l| !l.light.night || on > 0.0)
            .map(|l| (l.pos.distance(self.cam.target), l))
            .collect();
        // the effects' lights on top, at most their budget (no glow of theirs: they draw their
        // own sprites), the farthest lamps going when they're too many together
        let theirs = self.vfx_lights.iter().map(|l| (l.pos.distance(target), *l)).collect();
        let (lamps, theirs) = crate::lights::merge(lamps, theirs, self.particle_lights);
        for l in lamps {
            let k = l.light.intensity as f32 * if l.light.night { on } else { 1.0 };
            let c = world::color(&l.light.color);
            light.lights.push(crate::stage::spot_light(&l.light, l.pos, l.dir, k));
            glows.push(Glow { pos: l.pos, size: 0.3 + 0.15 * k, color: [c[0], c[1], c[2], (0.6 * k).min(1.0)] });
        }
        light.lights.extend(theirs);
        crate::platform::set_hook("lights", &light.lights.len().to_string());
        let rect_at = |x: f32, y: f32, z: f32, w: f32, d: f32, color: [f32; 4]| Shape { kind: ShapeKind::Rect { width: w, depth: d }, center: Vec3::new(x, y, z), color, additive: false };
        if !self.play {
            self.start_shapes(&mut shapes, &mut overlays);
        }
        match self.tool {
            Tool::Ground if self.ramp.on => self.ramp_shapes(&mut shapes),
            Tool::Ground if self.floorer.on => self.floor_shapes(&mut shapes),
            Tool::Build if self.draft.is_none() && self.blocks.place == blocks::BuildPlace::Floor => self.floor_shapes(&mut shapes),
            Tool::Ground if self.jump.on => self.jump_shapes(&mut shapes),
            Tool::Ground | Tool::Trees => {
                // on the cell under the pointer, on its own ground
                if let Some((x, z)) = self.ground_hit {
                    let size = (self.brush * 2 + 1) as f32;
                    let l = self.map.ground_at(x, z).unwrap_or_else(|| lowest_floor(&self.map));
                    let abyss = self.tool == Tool::Ground && self.abyss && !self.ramp.on && !self.floorer.on;
                    let color = if (self.tool == Tool::Trees && self.remove_cells) || abyss { [1.0, 0.35, 0.3, 0.4] } else { [1.0, 1.0, 1.0, 0.35] };
                    shapes.push(rect_at(x as f32 + 0.5, l as f32 * lh + 0.04, z as f32 + 0.5, size, size, color));
                    // painting a level: where it rises or sinks to, outlined (seen through the
                    // ground it sinks into)
                    if self.tool == Tool::Ground && self.set_level && !abyss && l != self.level {
                        let (cx, y, cz, h, t) = (x as f32 + 0.5, self.level as f32 * lh + 0.04, z as f32 + 0.5, size / 2.0, 0.08);
                        for (ox, oz, w, d) in [(0.0, -h, size + t, t), (0.0, h, size + t, t), (-h, 0.0, t, size - t), (h, 0.0, t, size - t)] {
                            overlays.push(rect_at(cx + ox, y, cz + oz, w, d, [1.0, 1.0, 1.0, 0.55]));
                        }
                        // a jump's ends keep their level: crimson
                        for (jx, jz) in self.brush_cells((x, z)).into_iter().filter(|&(jx, jz)| self.map.jump_end(jx, jz)) {
                            let y = self.map.ground_at(jx, jz).unwrap_or(0) as f32 * lh + 0.05;
                            shapes.push(rect_at(jx as f32 + 0.5, y, jz as f32 + 0.5, 0.94, 0.94, [1.0, 0.35, 0.3, 0.45]));
                        }
                    }
                }
            }
            Tool::Place if self.prop.as_ref().and_then(|id| self.content.props.get(id)).is_some_and(|q| q.ramp.is_some()) => {
                self.along_shapes(&mut shapes);
            }
            Tool::Place => {
                if let (Some(prop), Some(p)) = (&self.prop, self.plane_hit) {
                    let at = self.snap(prop, self.turn, p);
                    let fp = self.content.props.get(prop).map(|q| q.footprint).unwrap_or([1, 1]);
                    let quarter = ((self.turn / 90.0).round() as i64).rem_euclid(2) == 1;
                    let (w, d) = if quarter { (fp[1], fp[0]) } else { (fp[0], fp[1]) };
                    shapes.push(rect_at(at[0] as f32, self.level as f32 * lh + 0.04, at[1] as f32, w as f32, d as f32, [1.0, 1.0, 1.0, 0.4]));
                }
            }
            Tool::Build if self.draft.is_some() => self.build_shapes(&mut shapes, &mut overlays),
            Tool::Build => self.blocks_shapes(&mut overlays),
            Tool::Dig => self.dig_shapes(&mut overlays),
            Tool::Strokes => self.strokes_shapes(&mut overlays),
            Tool::Effects => self.vfx_place_shapes(&mut overlays),
            Tool::Select | Tool::Zones | Tool::Events => {}
        }
        self.zones_shapes(&mut shapes);
        self.template_shapes(&mut shapes);
        self.creature_billboards([tint.x, tint.y, tint.z, 1.0], &mut billboards, &mut shapes);
        self.actor_billboards([tint.x, tint.y, tint.z, 1.0], now, &mut billboards, &mut shapes);
        self.events_shapes(&mut shapes, now);
        self.timeline_frame(now, &mut billboards, &mut shapes, &mut glows);
        let mut animated = self.animated_draws(now);
        animated.extend(self.timeline_animated(now));
        animated.extend(self.walker_animated(now));
        self.animated_n = animated.len();
        if let Some(b) = self.selected_building.and_then(|i| self.map.buildings.get(i)) {
            let y = b.level as f32 * lh + 0.05;
            for (x, z) in b.map_cells() {
                shapes.push(rect_at(x as f32 + 0.5, y, z as f32 + 0.5, 1.0, 1.0, [1.0, 0.85, 0.2, 0.3]));
            }
        }
        if self.tool == Tool::Trees {
            let [x0, z0, x1, z1] = self.near_box();
            let low = lowest_floor(&self.map);
            for z in z0..z1 {
                for x in x0..x1 {
                    let i = self.map.index(x, z).unwrap();
                    let a = self.map.area[i];
                    if a > 0 {
                        let mut c = AREA_COLORS[(a as usize - 1) % AREA_COLORS.len()];
                        if Some(a as usize - 1) == self.area {
                            c[3] = 0.5;
                        }
                        let l = self.map.ground_at(x, z).unwrap_or(low);
                        shapes.push(rect_at(x as f32 + 0.5, l as f32 * lh + 0.05, z as f32 + 0.5, 1.0, 1.0, c));
                    }
                }
            }
        }
        if let Some(i) = self.selected {
            // (along a ramp: over the ramp's cells, on their level)
            if let Some(r) = self.along(i) {
                self.over_ramp(r, [1.0, 0.85, 0.2, 0.45], &mut shapes);
            } else if let Some((lo, hi)) = self.map.props.get(i).and_then(|p| self.prop_box(p)) {
                let c = (lo + hi) * 0.5;
                shapes.push(rect_at(c.x, lo.y + 0.05, c.z, hi.x - lo.x + 0.1, hi.z - lo.z + 0.1, [1.0, 0.85, 0.2, 0.45]));
            }
        }
        if let Some(p) = self.probe {
            let c = self.view_proj * p.extend(1.0);
            let (x, y) = (c.x / c.w, c.y / c.w);
            let sx = rect.left() + (x + 1.0) / 2.0 * rect.width();
            let sy = rect.top() + (1.0 - y) / 2.0 * rect.height();
            crate::platform::set_hook("point", &format!("{sx:.0},{sy:.0}"));
        }
        let see_through = self.see_through(now);
        crate::platform::set_hook("seethrough", &see_through.map(|(p, r)| format!("{:.2},{:.2},{:.2},{r}", p.x, p.y, p.z)).unwrap_or_default());
        let pushers = self.pushers(now);
        crate::platform::set_hook("pushers", &pushers.len().to_string());
        let pixel_zoom = PIXEL_DISTANCE / (self.cam.distance * self.cam.zoom).max(1.0);
        crate::platform::set_hook("pixelzoom", &format!("{pixel_zoom:.3}"));
        Frame {
            view_proj: self.view_proj,
            camera_pos: self.cam.eye(),
            light,
            shadows: true,
            billboards,
            shapes,
            glows,
            particles,
            gpu_particles,
            animated,
            streaks: vec![],
            time: (now / 1000.0) as f32,
            grid: self.grid,
            focus: self.focus_box(),
            dim: self.focus_dim(now),
            overlays,
            // the tools' marks on the floor under the water: seen through its surface
            marks_through_water: true,
            // the water thinned or hidden to work under it (the top bar's Water)
            water_opacity: self.water_opacity(now),
            toon: crate::stage::toon_look(&self.toon_settings()),
            // the pixelation's pixels grow and shrink with the camera
            retro: render::scene::Retro { zoom: pixel_zoom, ..self.retro },
            frost: self.frost,
            wind: crate::stage::wind_look(&self.wind_settings()),
            see_through,
            ceiling: self.ceiling(now),
            pushers,
            radiance: render::scene::Radiance { gi_ground: self.cam.target.y, ..crate::stage::radiance_look(&self.light_settings()) },
        }
    }

    /// The map's cells the camera can see round its target (x0, z0, x1, z1, out): what the
    /// tools' marks over cells go over (a big map's every cell would be too many).
    fn near_box(&self) -> [i32; 4] {
        let reach = (self.cam.distance * self.cam.zoom * 2.0 + 24.0) as i32;
        let (cx, cz) = (self.cam.target.x as i32, self.cam.target.z as i32);
        [(cx - reach).max(0), (cz - reach).max(0), (cx + reach).min(self.map.width as i32), (cz + reach).min(self.map.height as i32)]
    }

    /// What the trees and props in front of it are seen through for: the walker (at their
    /// chest), while there's one (on foot in the editor, and the overworld).
    fn see_through(&self, now: f64) -> Option<(Vec3, f32)> {
        self.walker.as_ref().map(|w| (w.pos(now) + Vec3::Y, SEE_THROUGH))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Fit on a flat map is as it always was; on a map with a tower near the world's top
    /// (a roof 124 units up: level 62 at two units a level, twice the game's height) the camera lifts half way and backs off until
    /// the roof is under the view's top edge, the ground still over its bottom edge.
    #[test]
    fn fit_sees_a_tower_near_the_worlds_top() {
        assert_eq!(fit_view(40.0, 30.0, 0.0, 4.0), (0.0, 52.5));
        let (y, d) = fit_view(40.0, 30.0, 0.0, 124.0);
        assert_eq!(y, 62.0);
        let cam = Camera { target: Vec3::new(20.0, y, 15.0), yaw: 0.0, pitch: 52.0, distance: d, zoom: 1.0 };
        let vp = cam.view_proj(1.6);
        let ndc = |p: Vec3| {
            let c = vp * p.extend(1.0);
            c.truncate() / c.w
        };
        for p in [Vec3::new(20.0, 124.0, 15.0), Vec3::new(20.0, 0.0, 15.0), Vec3::new(20.0, 124.0, 30.0), Vec3::new(20.0, 0.0, 0.0)] {
            let n = ndc(p);
            assert!(n.y.abs() < 1.0 && (0.0..1.0).contains(&n.z), "{p} at {n}");
        }
    }

    /// A container selected: its Holds picker lists the items that aren't droppable (a
    /// gathered one and one from neither), never a droppable one; a droppable one it holds
    /// stays shown, with a word.
    #[test]
    fn the_holds_picker_lists_no_droppable_item() {
        let mut ed = jumps::tests::editor();
        let mut c = (*ed.content).clone();
        let item = |id: &str, source: &str| content::Item { id: id.into(), name: id.into(), pocket: "items".into(), source: source.into(), ..Default::default() };
        for i in [item("fur_tuft", "drop"), item("potion", "gather"), item("map", "")] {
            c.items.put(i, Space::Content);
        }
        c.props.put(content::Prop { id: "chest".into(), name: "Chest".into(), category: "container".into(), footprint: [1, 1], ..Default::default() }, Space::Content);
        ed.content = Arc::new(c);
        ed.map.props.push(Placed { prop: "chest".into(), at: [4.5, 4.5], level: 1, item: Some("potion".into()), ..Default::default() });
        ed.selected = Some(ed.map.props.len() - 1);
        let ctx = egui::Context::default();
        crate::title::install_fonts(&ctx);
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1400.0, 900.0));
        let frame = |ed: &mut MapEditor| {
            crate::platform::clear_hooks();
            let mut out = ctx.run_ui(egui::RawInput { screen_rect: Some(screen), ..Default::default() }, |ui| ed.inspector(ui));
            out.textures_delta.clear();
        };
        frame(&mut ed);
        assert_eq!(crate::platform::hook("holdable").as_deref(), Some("potion,map"), "never the droppable fur tuft");
        assert!(crate::platform::hook("uiPlacedItem").is_some() && crate::platform::hook("holdsdropped").is_none());
        ed.map.props.last_mut().unwrap().item = Some("fur_tuft".into());
        frame(&mut ed);
        assert_eq!(crate::platform::hook("holdsdropped").as_deref(), Some("fur_tuft"), "a droppable one held: a word");
        assert_eq!(ed.map.props.last().unwrap().item.as_deref(), Some("fur_tuft"), "kept as it is, for the check to say");
    }

    /// The elevation field's sliders: the one on the level's side shows it, the other rests at
    /// its inner end; the arrows stop at the world's ends.
    #[test]
    fn the_elevation_field_shows_one_side_and_stops_at_the_ends() {
        assert_eq!(level_sliders(-7), [(-7, true), (1, false)]);
        assert_eq!(level_sliders(0), [(-1, false), (1, false)]);
        assert_eq!(level_sliders(60), [(-1, false), (60, true)]);
        // the sliders share what's left of the row: full width when there's room, narrower in
        // a narrow panel, never under 16, one slider taking it all in a world with no depths
        assert_eq!(level_slider_width(400.0, 132.0, 2), 56.0);
        assert_eq!(level_slider_width(184.0, 132.0, 2), 26.0);
        assert_eq!(level_slider_width(100.0, 132.0, 2), 16.0);
        assert_eq!(level_slider_width(184.0, 132.0, 1), 52.0);
        let mut ed = jumps::tests::editor();
        (ed.min_level, ed.max_level, ed.level) = (-3, 4, 4);
        assert_eq!(ed.step_level(true), 4);
        assert_eq!(ed.step_level(false), 3);
        ed.level = -3;
        assert_eq!((ed.step_level(false), ed.step_level(true)), (-3, -2));
    }

    /// The editor's top is the world's, no higher than a map's rows can write (61, 'Z'): a
    /// world set higher (past what a level holds, even) stops there and never wraps round; a
    /// cell at the world's top is saved as its own character, read back the same.
    #[test]
    fn the_editors_top_is_the_worlds_and_no_higher_than_a_row_writes() {
        let with = |max_level: u8| {
            let mut c = content::Content::default();
            c.settings.put(content::Settings { max_level, ..Default::default() }, content::Space::Content);
            MapEditor::new(Arc::new(c), None, crate::platform::Files::new(std::env::temp_dir().join("battle-frontier-top").to_str().unwrap()))
        };
        for (set, top) in [(60, 60), (61, 61), (100, 61), (255, 61)] {
            let mut ed = with(set);
            assert_eq!(ed.max_level, top, "{set}");
            ed.level = top;
            assert_eq!(ed.step_level(true), top, "{set}: no higher, no wrap");
            ed.level = top - 1;
            assert_eq!(ed.step_level(true), top);
        }
        let mut ed = jumps::tests::editor();
        let i = ed.map.index(3, 2).unwrap();
        ed.map.level[i] = 60;
        let record = ed.map.records().0;
        assert_eq!(record.levels[2].chars().nth(3), Some('Y'));
        assert_eq!(world::WorldMap::from_record(&record).level[i], 60);
    }

    /// The level keys go from the world's lowest level to its highest and never onto the Abyss;
    /// the Ground brush paints levels below 0 and the Abyss (not where something stands), saved
    /// as their row characters; the pointer finds ground below 0 and the Abyss's cells.
    #[test]
    fn the_ground_brush_paints_below_0_and_the_abyss() {
        let mut ed = jumps::tests::editor();
        assert_eq!((ed.min_level, ed.max_level), (-20, 60));
        ed.level = -19;
        ed.level = ed.step_level(false);
        assert_eq!(ed.level, -20);
        assert_eq!(ed.step_level(false), -20, "no lower than the world's lowest");
        ed.level = 60;
        assert_eq!(ed.step_level(true), 60, "no higher than the world's highest");
        // a level below 0, then the Abyss: the level picked stays a level
        (ed.set_level, ed.level, ed.brush) = (true, -1, 0);
        ed.paint_ground((8, 4));
        ed.abyss = true;
        ed.paint_ground((9, 4));
        assert_eq!((ed.map.level_at(8, 4), ed.map.level_at(9, 4), ed.level), (Some(-1), Some(content::ABYSS), -1));
        // not under the hut, nor under a prop
        ed.map.props.push(Placed { prop: "rock".into(), at: [10.5, 4.5], level: 1, ..Default::default() });
        ed.paint_ground((2, 8));
        assert!(ed.status.contains("Nothing can stand on the Abyss: building \"hut\" is at 2, 8"), "{}", ed.status);
        ed.paint_ground((10, 4));
        assert!(ed.status.contains("\"rock\" is at 10, 4"), "{}", ed.status);
        assert_eq!((ed.map.level_at(2, 8), ed.map.level_at(10, 4)), (Some(1), Some(1)));
        // saved: '!' for -1, '~' for the Abyss
        let (saved, _) = ed.map.records();
        assert_eq!(&saved.levels[4][8..11], "!~1", "{:?}", saved.levels[4]);
        // the pointer, straight down: ground far below 0, and the Abyss (where the lowest
        // ground is)
        ed.map.level[4 * 12 + 8] = -12;
        let down = |x: f32, z: f32| MapEditor::ground(&ed.map, 1.0, Vec3::new(x, 20.0, z), Vec3::NEG_Y);
        assert_eq!((down(8.5, 4.5), down(9.5, 4.5), down(10.5, 4.5)), (Some((8, 4)), Some((9, 4)), Some((10, 4))));
    }

    /// The ocean floor is ground below 0 painted as any other: the brush's terrain and level
    /// on every cell, undone and redone whole, never refused; a word when no water is beside it,
    /// none beside the pond, none when only the terrain changes.
    #[test]
    fn the_ground_brush_paints_the_ocean_floor() {
        let mut ed = jumps::tests::editor();
        let cell = |ed: &MapEditor, x: i32, z: i32| (ed.map.terrain_at(x, z).unwrap().to_string(), ed.map.level_at(x, z).unwrap());
        // beside the pond (8, 2): a 3x3 of dirt at -5, no word
        (ed.set_level, ed.level, ed.brush, ed.terrain) = (true, -5, 1, "dirt".into());
        ed.checkpoint();
        ed.paint_ground((8, 4));
        assert!(ed.status.is_empty(), "{}", ed.status);
        for (x, z) in [(7, 3), (8, 4), (9, 5)] {
            assert_eq!(cell(&ed, x, z), ("dirt".to_string(), -5));
        }
        assert_eq!(cell(&ed, 8, 2), ("pond".to_string(), 1), "the water beside it is left alone");
        // undone, the ground and its level come back; redone, the floor again
        ed.undo();
        assert_eq!(cell(&ed, 8, 4), ("grass".to_string(), 1));
        ed.redo();
        assert_eq!(cell(&ed, 8, 4), ("dirt".to_string(), -5));
        // far from water, down to -20: painted all the same, with a word
        ed.level = -20;
        ed.paint_ground((2, 4));
        assert_eq!(cell(&ed, 2, 4), ("dirt".to_string(), -20));
        assert!(ed.status.starts_with("Level -20 under no water"), "{}", ed.status);
        // water painted below 0 itself (a sunken lake): no word
        ed.status.clear();
        ed.terrain = "pond".into();
        ed.paint_ground((2, 1));
        assert_eq!(cell(&ed, 2, 1), ("pond".to_string(), -20));
        assert!(ed.status.is_empty(), "{}", ed.status);
        // "set the level" off: only the terrain changes, the floor keeps its level
        (ed.set_level, ed.terrain) = (false, "grass".into());
        ed.paint_ground((8, 4));
        assert_eq!(cell(&ed, 8, 4), ("grass".to_string(), -5));
        assert!(ed.status.is_empty(), "{}", ed.status);
        // saved as the row characters of -5 and -20, and back
        let (saved, _) = ed.map.records();
        assert_eq!(&saved.levels[4][1..4], "[[[", "{:?}", saved.levels[4]);
        assert_eq!(&saved.levels[4][7..10], "&&&", "{:?}", saved.levels[4]);
    }

    /// The water's surface takes no part in the pointer's pick: a ray coming down at a slant
    /// over the sea (at -1 and at -4) and over a sunken lake (water at -2 in dry ground) picks
    /// the floor cell it's aimed at, under the water, not where it crosses the surface at 0;
    /// the brush then paints that cell (its terrain and level), and the eyedropper's cell is it.
    #[test]
    fn the_pointer_picks_the_floor_under_the_water() {
        let mut ed = jumps::tests::editor();
        let i = |x: i32, z: i32| z as usize * ed.map.width + x as usize;
        // the sea along the west: -4 in columns 0 and 1, -1 in 2 and 3; a sunken lake at -2
        // in the dry ground (5 to 6, 5 to 6), its banks at 1
        for z in 0..ed.map.height as i32 {
            for (x, l) in [(0, -4), (1, -4), (2, -1), (3, -1)] {
                let k = i(x, z);
                (ed.map.level[k], ed.map.terrain[k]) = (l, ed.map.terrain[i(8, 2)]);
            }
        }
        for (x, z) in [(5, 5), (6, 5), (5, 6), (6, 6)] {
            let k = i(x, z);
            (ed.map.level[k], ed.map.terrain[k]) = (-2, ed.map.terrain[i(8, 2)]);
        }
        assert_eq!(ed.map.terrain_at(5, 5), Some("pond"));
        // over the sea from the west, looking down east at 45°: it crosses the surface (0) one
        // to four cells before the floor it's aimed at; into the lake steeply, from either side
        let (sea, from_west, from_east) = (Vec3::new(1.0, -1.0, 0.0).normalize(), Vec3::new(0.2, -1.0, 0.0).normalize(), Vec3::new(-0.2, -1.0, 0.0).normalize());
        let aim = |ed: &MapEditor, x: i32, z: i32, dir: Vec3| {
            let floor = Vec3::new(x as f32 + 0.5, ed.map.level_at(x, z).unwrap() as f32, z as f32 + 0.5);
            MapEditor::ground(&ed.map, 1.0, floor - dir * 30.0, dir)
        };
        for (x, z, l, dir) in [(0, 4, -4, sea), (1, 7, -4, sea), (2, 4, -1, sea), (3, 3, -1, sea), (5, 5, -2, from_east), (6, 6, -2, from_west)] {
            assert_eq!(ed.map.level_at(x, z), Some(l));
            assert_eq!(aim(&ed, x, z, dir), Some((x, z)), "aimed at {x}, {z} (level {l})");
        }
        // the brush paints the cell picked: dirt at -3 where the sea was -4, grass at -5 in the lake
        (ed.set_level, ed.brush) = (true, 0);
        for (x, z, level, terrain, dir) in [(1, 7, -3, "dirt", sea), (6, 6, -5, "grass", from_west)] {
            (ed.level, ed.terrain) = (level, terrain.into());
            let hit = aim(&ed, x, z, dir).unwrap();
            ed.paint_ground(hit);
            assert_eq!((ed.map.terrain_at(x, z), ed.map.level_at(x, z)), (Some(terrain), Some(level)));
            // the cells beside it, under the same water, left alone
            assert_ne!(ed.map.level_at(x + 1, z), Some(level));
        }
    }

    /// The Abyss reads apart from the levels: named and red, levels below 0 blue, 0 and up
    /// plain; the lowest ground leaves the Abyss out.
    #[test]
    fn the_abyss_is_named_apart_from_the_levels() {
        assert_eq!(level_text(content::ABYSS), ("the Abyss".to_string(), Some(ABYSS_RED)));
        assert_eq!(level_text(-20), ("level -20".to_string(), Some(BELOW_0)));
        assert_eq!(level_text(0), ("level 0".to_string(), None));
        assert_eq!(level_text(9).1, None);
        let mut ed = jumps::tests::editor();
        assert_eq!(lowest_floor(&ed.map), 0, "a map with no ground below 0: the lowest is 0");
        ed.map.level[4 * 12 + 9] = content::ABYSS;
        assert_eq!(lowest_floor(&ed.map), 0, "the Abyss isn't ground");
        ed.map.level[4 * 12 + 8] = -7;
        assert_eq!(lowest_floor(&ed.map), -7);
    }

    /// Painting puts no mark over the Abyss's cells: they show as the shader's dark water
    /// alone, with as many shapes over the map as without the Abyss.
    #[test]
    fn painting_leaves_no_mark_over_the_abyss() {
        let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(800.0, 600.0));
        let mut ed = jumps::tests::editor();
        ed.tool = Tool::Ground;
        assert!(ed.painting());
        let before = ed.frame(0.0, rect).shapes.len();
        ed.map.level[4 * 12 + 9] = content::ABYSS;
        assert_eq!(ed.frame(0.0, rect).shapes.len(), before);
    }

    /// The tests' turns with GAME_ROOT (`test_root`).
    #[cfg(not(target_arch = "wasm32"))]
    static GAME_ROOT_TURN: std::sync::Mutex<()> = std::sync::Mutex::new(());

    /// A test's root (`test_root`): its folder, and its turn with GAME_ROOT.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) struct Root {
        path: std::path::PathBuf,
        _turn: std::sync::MutexGuard<'static, ()>,
    }

    /// Where a test that saves writes: a folder of its own in the temp dir,
    /// `bf-editor-tests-<pid>-<name>` (an empty `content/data/props` in it), GAME_ROOT pointed at
    /// it. GAME_ROOT is one for the process, so the tests holding a root take turns: the next one
    /// waits until this one is dropped at its test's end (failed or not), its folder with it.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn test_root(name: &str) -> Root {
        // (a test that fails in its turn leaves the lock poisoned: the others still take theirs)
        let turn = GAME_ROOT_TURN.lock().unwrap_or_else(|e| e.into_inner());
        let path = std::env::temp_dir().join(format!("bf-editor-tests-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(path.join("content/data/props")).unwrap();
        std::env::set_var("GAME_ROOT", &path);
        Root { path, _turn: turn }
    }

    #[cfg(not(target_arch = "wasm32"))]
    impl std::ops::Deref for Root {
        type Target = std::path::PathBuf;

        fn deref(&self) -> &std::path::PathBuf {
            &self.path
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    impl Drop for Root {
        fn drop(&mut self) {
            // the folder first; the turn goes after, with the guard
            let _ = std::fs::remove_dir_all(&self.path);
        }
    }

    /// A folder of its own under build/tests, for files written as the editor writes them.
    fn scratch(name: &str) -> std::path::PathBuf {
        let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../build/tests").join(format!("mapedit-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        root
    }

    /// A map the editor wrote, opened again in the editor from its files.
    fn reopen(ed: &mut MapEditor, root: &std::path::Path, id: &str) {
        let loaded = content::disk::load(root);
        let mut c = (*ed.content).clone();
        c.maps.put(loaded.maps.get(id).unwrap().clone(), Space::Content);
        ed.content = Arc::new(c);
        // (changed: opened from its record, not stepped into from a neighbour)
        ed.dirty = true;
        ed.open(id);
    }

    /// Undo and redo take back and give again one dab at a time: a level below 0, then the
    /// Abyss on top of it; the level picked stays a level all along.
    #[test]
    fn undo_and_redo_take_back_the_ocean_floor_and_the_abyss() {
        let mut ed = jumps::tests::editor();
        (ed.set_level, ed.level, ed.brush) = (true, -1, 0);
        ed.checkpoint();
        ed.paint_ground((8, 4));
        ed.checkpoint();
        ed.abyss = true;
        ed.paint_ground((8, 4));
        ed.paint_ground((9, 4));
        let at = |ed: &MapEditor| (ed.map.level_at(8, 4).unwrap(), ed.map.level_at(9, 4).unwrap());
        assert_eq!(at(&ed), (content::ABYSS, content::ABYSS));
        ed.undo();
        assert_eq!(at(&ed), (-1, 1), "the Abyss taken back: the floor under it again");
        ed.undo();
        assert_eq!(at(&ed), (1, 1), "the floor taken back: the ground as it was");
        ed.redo();
        assert_eq!(at(&ed), (-1, 1));
        ed.redo();
        assert_eq!(at(&ed), (content::ABYSS, content::ABYSS));
        assert_eq!(ed.level, -1);
    }

    /// Saved to its file and opened again: -1, -20 and the Abyss come back where they were,
    /// and saved once more, the file is word for word the same.
    #[test]
    fn the_ocean_floor_and_the_abyss_come_back_from_their_file() {
        let mut ed = jumps::tests::editor();
        (ed.set_level, ed.brush) = (true, 0);
        for (cell, level, abyss) in [((8, 4), -1, false), ((9, 4), -20, false), ((10, 4), -20, true)] {
            (ed.level, ed.abyss) = (level, abyss);
            ed.paint_ground(cell);
        }
        let root = scratch("ocean-floor");
        let (record, chunks) = ed.map.records();
        assert!(!record.chunked() && chunks.is_empty());
        let path = content::disk::save(&root, Space::Content, &record).unwrap();
        let written = std::fs::read_to_string(&path).unwrap();
        assert!(written.contains("\"11111011![~1\""), "the row of -1, -20 and the Abyss: {written}");
        reopen(&mut ed, &root, "field");
        let level = |x| ed.map.level_at(x, 4).unwrap();
        assert_eq!((level(8), level(9), level(10), level(7)), (-1, -20, content::ABYSS, 1));
        assert_eq!(ed.map.level_at(8, 2), Some(1), "the pond's cell as it was");
        assert!(!ed.dirty);
        assert_eq!(content::to_text(&ed.map.records().0), written, "saved again: the same file");
        let (saved, _) = ed.map.records();
        assert_eq!(&saved.levels[4][7..11], "1![~", "{:?}", saved.levels[4]);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// A map of the game's with no ground below 0, opened in the editor, a level painted and
    /// undone (and a level below 0 painted and undone), saved: its file word for word as it was.
    #[test]
    fn an_old_map_goes_through_the_editor_unchanged() {
        let game = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
        let was = std::fs::read_to_string(game.join("content/data/maps/test_meadow.json")).unwrap().replace("\r\n", "\n");
        let record: content::Map = serde_json::from_str(&was).unwrap();
        assert!(!record.chunked(), "a map of rows");
        let mut ed = jumps::tests::editor();
        let mut c = (*ed.content).clone();
        c.maps.put(record, Space::Content);
        ed.content = Arc::new(c);
        ed.dirty = true;
        ed.open("test_meadow");
        assert_eq!(ed.map.id, "test_meadow");
        assert!(ed.map.level.iter().all(|&l| l >= 0), "an old map: nothing below 0");
        (ed.set_level, ed.brush, ed.terrain) = (true, 1, ed.map.terrains[0].clone());
        for level in [3, -1] {
            ed.level = level;
            ed.checkpoint();
            ed.paint_ground((4, 4));
            assert_eq!(ed.map.level_at(4, 4), Some(level));
            ed.undo();
        }
        let root = scratch("old-map");
        let path = content::disk::save(&root, Space::Content, &ed.map.records().0).unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), was);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// The shared editor with a hill at level 5 in the east (x 7 to 11) and a hollow from 1 to
    /// 3 dug under 9, 4.
    fn hollowed() -> MapEditor {
        let mut ed = jumps::tests::editor();
        for z in 0..10 {
            for x in 7..12 {
                ed.map.level[z * 12 + x] = 5;
            }
        }
        let content = ed.content.clone();
        for s in [1, 2] {
            assert_eq!(ed.map.dig(9, 4, s, -20, &content), Ok(world::Dug::Opened));
        }
        assert_eq!(ed.map.voids_at(9, 4), &[content::Void { at: [9, 4], from: 1, to: 3 }][..]);
        ed
    }

    /// What validation says of the editor's map as saved, about its voids.
    fn void_problems(ed: &MapEditor) -> Vec<String> {
        let mut c = (*ed.content).clone();
        c.maps.put(ed.map.records().0, Space::Content);
        c.validate().into_iter().filter(|p| p.contains("void")).collect()
    }

    /// The map saved and read back as a load does.
    fn round_trip(ed: &MapEditor) -> world::WorldMap {
        let (map, chunks) = ed.map.records();
        world::WorldMap::from_chunks(&map, &chunks)
    }

    /// The Ground tool sinking a cell to level 2 over its hollow from 1 to 3: the saved map
    /// validates and opens back with the top at 2.
    #[test]
    fn sinking_a_cell_over_a_hollow_keeps_its_voids_valid() {
        let mut ed = hollowed();
        (ed.set_level, ed.level, ed.brush) = (true, 2, 0);
        ed.paint_ground((9, 4));
        assert_eq!(ed.map.level_at(9, 4), Some(2));
        assert!(ed.map.voids_at(9, 4).iter().all(|v| v.to < 2), "{:?}", ed.map.voids_at(9, 4));
        assert_eq!(void_problems(&ed), Vec::<String>::new());
        let back = round_trip(&ed);
        assert_eq!(back.level_at(9, 4), Some(2), "the top seen in the editor");
        assert_eq!(back.voids, ed.map.voids);
    }

    /// The Abyss painted on a cell with a hollow: no void is left on it.
    #[test]
    fn the_abyss_over_a_hollow_leaves_no_void() {
        let mut ed = hollowed();
        (ed.abyss, ed.brush) = (true, 0);
        ed.paint_ground((9, 4));
        assert_eq!(ed.map.level_at(9, 4), Some(content::ABYSS));
        assert!(ed.map.voids_at(9, 4).is_empty(), "{:?}", ed.map.voids_at(9, 4));
        assert_eq!(void_problems(&ed), Vec::<String>::new());
        let back = round_trip(&ed);
        assert_eq!((back.level_at(9, 4), back.voids.len()), (Some(content::ABYSS), 0));
    }

    /// A building on level 2 put over the hollow levels its cells: the saved map validates
    /// and opens back with them at 2.
    #[test]
    fn a_building_levelling_a_cell_over_a_hollow_keeps_its_voids_valid() {
        let mut ed = hollowed();
        ed.map.buildings.push(content::Building { id: "shed".into(), name: "Shed".into(), at: [9, 4], level: 2, cells: vec!["##".into(), "##".into()], floors: vec![content::Floor::default()], ..Default::default() });
        ed.settle(1);
        assert_eq!(ed.map.level_at(9, 4), Some(2));
        assert!(ed.map.voids_at(9, 4).iter().all(|v| v.to < 2), "{:?}", ed.map.voids_at(9, 4));
        assert_eq!(void_problems(&ed), Vec::<String>::new());
        let back = round_trip(&ed);
        assert_eq!(back.level_at(9, 4), Some(2), "the floor the building stands on");
        assert_eq!(back.voids, ed.map.voids);
    }

    /// The env var a child run of `play_ignores_map_edit_hooks` is started with.
    const PLAY_HOOKS_ALONE: &str = "BF_PLAY_HOOKS_ALONE";

    /// The committed block house, played or open in the editor, up (a map held as rows is up
    /// at once; a chunked one would wait for its files).
    fn block_house(play: bool) -> MapEditor {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let (c, files) = (Arc::new(content::disk::load(&root)), crate::platform::Files::new(root.to_str().unwrap()));
        let mut ed = if play { MapEditor::new_play(c, "block_house", files, None) } else { MapEditor::new(c, Some("block_house"), files) };
        for _ in 0..100 {
            if ed.loading.is_none() {
                break;
            }
            ed.poll_loading();
        }
        assert!(ed.playing() == play && ed.loading.is_none() && ed.map.id == "block_house");
        ed
    }

    /// The map as saved, to compare.
    fn saved(ed: &MapEditor) -> String {
        serde_json::to_string(&ed.map.records()).unwrap()
    }

    /// While the game is playing, the checks' map-editing hooks (`stroke:`, `solve:`,
    /// `review:`, `requests`) do nothing: the map stays as it was opened, no solver runs and
    /// the editor's windows stay shut. The map is checked here; the solve counters are
    /// process-wide and other tests solve beside this one, so they are checked in a child run
    /// of this test alone.
    #[test]
    fn play_ignores_map_edit_hooks() {
        let alone = std::env::var_os(PLAY_HOOKS_ALONE).is_some();
        let child = (!alone).then(|| {
            let name = format!("{}::play_ignores_map_edit_hooks", module_path!().split_once("::").map_or(module_path!(), |(_, m)| m));
            let exe = std::env::current_exe().unwrap();
            std::process::Command::new(exe).args([name.as_str(), "--exact", "--test-threads=1", "--nocapture"]).env(PLAY_HOOKS_ALONE, "1").output().unwrap()
        });
        let mut ed = block_house(true);
        let (before, wfc, so_far) = (saved(&ed), world::solves::wfc(), world::solves::so_far());
        ed.stroke_command("draw,path,1,2,2,6,2");
        ed.solve_command("off,curves");
        ed.solve_command("on,curves");
        ed.solve_command("reroll");
        ed.review_ask(7);
        ed.open_requests();
        let mut problems = vec![];
        if saved(&ed) != before {
            problems.push(format!("the map changed while playing ({} strokes, {} modules)", ed.map.strokes.len(), ed.map.modules.len()));
        }
        if ed.reviewer.open || ed.reviewer.want.is_some() || ed.requests.open {
            problems.push(format!("an editor window asked for while playing: review {} (#{:?}), requests {}", ed.reviewer.open, ed.reviewer.want, ed.requests.open));
        }
        if alone && (world::solves::wfc(), world::solves::so_far()) != (wfc, so_far) {
            problems.push(format!("solved while playing: wfc {wfc} -> {}, (floors, railings) {so_far:?} -> {:?}", world::solves::wfc(), world::solves::so_far()));
        }
        if let Some(out) = child {
            if !String::from_utf8_lossy(&out.stdout).contains("running 1 test") {
                problems.push(format!("the child run didn't find this test:\n{}", String::from_utf8_lossy(&out.stdout)));
            } else if !out.status.success() {
                problems.push(format!("the child run alone failed:\n{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr)));
            }
        }
        assert!(problems.is_empty(), "{}", problems.join("\n"));
    }

    /// The same hooks in the editor (not playing) still do their work: the stroke is drawn
    /// with its pieces, a stroke drawn with the curves off waits for them to be on again,
    /// Re-roll answers as the Build panel's does, the windows open.
    #[test]
    fn the_editor_takes_map_edit_hooks() {
        let mut ed = block_house(false);
        let before = saved(&ed);
        let curves = |ed: &MapEditor| ed.map.modules.iter().filter(|p| p.layer == content::ModuleLayer::Stroke).count();
        ed.stroke_command("draw,path,1,2,2,6,2");
        assert_eq!((ed.map.strokes.len(), saved(&ed) != before), (1, true), "{}", ed.status);
        let laid = curves(&ed);
        assert!(laid > 0, "{}", ed.status);
        ed.solve_command("off,curves");
        ed.stroke_command("draw,path,1,2,18,6,18");
        assert_eq!((ed.map.strokes.len(), curves(&ed)), (2, laid), "{}", ed.status);
        ed.solve_command("on,curves");
        assert!(curves(&ed) > laid, "{}", ed.status);
        ed.solve_command("reroll");
        assert!(ed.status.starts_with("Blocks:"), "{}", ed.status);
        ed.review_ask(7);
        ed.open_requests();
        assert!(ed.reviewer.open && ed.reviewer.want == Some(7) && ed.requests.open);
    }
}
