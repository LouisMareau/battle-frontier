//! Laid modules drawn: the solver's answer as the map keeps it (`Map::modules`), each module's
//! model at its node, mirrored then turned as laid. Drawing never solves: what's laid is drawn,
//! and the `wfc` header's version is a marker nobody reads here. Where there's no model to draw
//! (a module whose id no module has any more, or whose model isn't loaded), plain boxes stand
//! for the blocks it fills, so a stale map is drawn plainly rather than not at all.
//!
//! The node `[x, z]` is the corner shared by cells `x - 1` and `x` along x, `z - 1` and `z`
//! along z; a module laid there fills the cube from its blocks' middles to their middles: one
//! cell wide, one level high, its middle `slab + 1` levels up.

use glam::{Mat4, Vec3};

use content::socket::{mirror_code, occupancy_code, turn_code};
use content::{Content, ModuleLayer, ModulePut};

use crate::mesh::{tile_placement, Mesh, Models, Scene};
use crate::WorldMap;

/// The plain boxes' colour: stone grey.
const PLAIN: [f32; 4] = [0.62, 0.6, 0.56, 1.0];

/// The key a module's model is kept under in `Models` (props' are under their own ids).
pub fn model_key(module: &str) -> String {
    format!("module:{module}")
}

/// Where a laid module stands: its node's middle.
pub fn node_centre(p: &ModulePut, level_height: f32) -> Vec3 {
    Vec3::new(
        p.at[0] as f32,
        (p.slab as f32 + 1.0) * level_height,
        p.at[1] as f32,
    )
}

/// Where a laid stroke module stands: its cell's middle (`at` is the cell), on the cell's
/// ground as the map has it now (read when drawing: the ground under a stroke can change).
pub fn cell_centre(map: &WorldMap, p: &ModulePut, level_height: f32) -> Vec3 {
    let level = map.ground_at(p.at[0], p.at[1]).unwrap_or(0);
    Vec3::new(p.at[0] as f32 + 0.5, level as f32 * level_height, p.at[1] as f32 + 0.5)
}

/// How a laid module is drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Look {
    /// its model (`model_key`)
    Model,
    /// plain boxes for these blocks (an occupancy as `socket` has it: bit `slab * 4 + place`,
    /// places nw, ne, sw, se), as laid
    Boxes(u8),
    /// nothing: a module filling nothing or everything, or one off the volume layer with no
    /// model
    Nothing,
}

/// The blocks a module's occupancy fills once laid mirrored (`flip`) and turned.
pub fn laid_code(code: u8, turn: u8, flip: bool) -> u8 {
    let mut c = if flip { mirror_code(code) } else { code };
    for _ in 0..turn % 4 {
        c = turn_code(c);
    }
    c
}

/// The map's own blocks round a volume node: what a module laid there would fill.
pub fn blocks_code(map: &WorldMap, p: &ModulePut) -> u8 {
    let [x, z] = p.at;
    let cells = [(x - 1, z - 1), (x, z - 1), (x - 1, z), (x, z)];
    let mut code = 0;
    for (s, slab) in [p.slab, p.slab.saturating_add(1)].into_iter().enumerate() {
        for (place, &(cx, cz)) in cells.iter().enumerate() {
            if map
                .blocks
                .iter()
                .any(|b| b.at == [cx, cz] && b.slab == slab)
            {
                code |= 1 << (s * 4 + place);
            }
        }
    }
    code
}

/// How a laid module is drawn: its model when it's loaded; else boxes for what it fills; and
/// for an id no module has (a stale map), boxes for the map's blocks round its node.
pub fn look(map: &WorldMap, content: &Content, p: &ModulePut, models: &Models) -> Look {
    match content.modules.get(&p.module) {
        Some(m) if models.contains_key(&model_key(&m.id)) => Look::Model,
        Some(m) if m.mesh.is_empty() => Look::Nothing,
        Some(m) => match occupancy_code(m) {
            Some(code) if m.layer == ModuleLayer::Volume => {
                Look::Boxes(laid_code(code, p.turn, p.flip))
            }
            _ => Look::Nothing,
        },
        None if p.layer == ModuleLayer::Volume => Look::Boxes(blocks_code(map, p)),
        None => Look::Nothing,
    }
}

/// Plain boxes for the blocks of `code` round a node's middle: each half a cell across and half
/// a level high, in its eighth of the node's cube.
pub fn boxes(code: u8, centre: Vec3, level_height: f32) -> Mesh {
    let mut m = Mesh::default();
    let half = level_height / 2.0;
    for bit in (0..8).filter(|b| code >> b & 1 == 1) {
        let (slab, place) = (bit / 4, bit % 4);
        let x = if place % 2 == 0 { -0.5 } else { 0.0 };
        let z = if place < 2 { -0.5 } else { 0.0 };
        let y = if slab == 0 { -half } else { 0.0 };
        let lo = centre + Vec3::new(x, y, z);
        crate::buildings::aabb(&mut m, lo, lo + Vec3::new(0.5, half, 0.5), PLAIN);
    }
    m
}

/// Every module laid on the map, drawn.
pub fn modules(map: &WorldMap, content: &Content, level_height: f32, models: &Models) -> Scene {
    modules_region(map, content, level_height, models, crate::mesh::whole(map))
}

/// The cell a node is drawn with: its south-east one, kept on the map (a chunk file's own).
pub fn node_cell(map: &WorldMap, at: [i32; 2]) -> (i32, i32) {
    (at[0].clamp(0, map.width as i32 - 1), at[1].clamp(0, map.height as i32 - 1))
}

/// The modules laid in a region (`[x0, z0, x1, z1]` of cells, by `node_cell`), drawn.
pub fn modules_region(map: &WorldMap, content: &Content, level_height: f32, models: &Models, region: [i32; 4]) -> Scene {
    let mut out = Scene::default();
    let inside = |(x, z): (i32, i32)| x >= region[0] && z >= region[1] && x < region[2] && z < region[3];
    // (a stroke piece's `at` is its cell, which `node_cell` keeps)
    for p in map.modules.iter().filter(|p| inside(node_cell(map, p.at))) {
        let centre = match p.layer {
            ModuleLayer::Stroke => cell_centre(map, p, level_height),
            _ => node_centre(p, level_height),
        };
        match look(map, content, p, models) {
            Look::Model => {
                if let Some(model) = models.get(&model_key(&p.module)) {
                    out.append(&model.scene, tile_placement(centre, p.turn % 4, p.flip));
                }
            }
            Look::Boxes(code) => out
                .plain
                .append(&boxes(code, centre, level_height), Mat4::IDENTITY),
            Look::Nothing => {}
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gltf_in::Model;
    use content::{Block, Map, Module, Occupancy, Space, Wfc};

    fn corner() -> Module {
        Module {
            id: "wall_outer_corner".into(),
            mesh: "models/wall_outer_corner.glb".into(),
            weight: 2,
            mirror: true,
            occupancy: Some(Occupancy {
                low: "0001".into(),
                high: "0000".into(),
            }),
            ..Default::default()
        }
    }

    fn put(module: &str, at: [i32; 2], slab: i8, turn: u8, flip: bool) -> ModulePut {
        ModulePut {
            layer: ModuleLayer::Volume,
            at,
            slab,
            module: module.into(),
            turn,
            flip,
            by_hand: false,
        }
    }

    /// A 4 x 3 map with a block south-east of node (2, 1) on slab 0, and a corner laid there.
    fn map(module: &str) -> Map {
        let mut m = Map {
            id: "yard".into(),
            width: 4,
            height: 3,
            ..Default::default()
        };
        m.legend.insert("g".into(), "grass".into());
        m.terrain = vec!["gggg".into(); 3];
        m.levels = vec!["0000".into(); 3];
        m.blocks = vec![Block {
            at: [2, 1],
            slab: 0,
            style: String::new(),
        }];
        m.modules = vec![put(module, [2, 1], 0, 0, false)];
        m.wfc.insert("volume".into(), Wfc { seed: 7, v: 1 });
        m
    }

    fn content() -> Content {
        let mut c = Content::default();
        c.modules.put(corner(), Space::Content);
        c
    }

    /// The vertices' positions, to compare two drawings.
    fn positions(s: &Scene) -> Vec<[f32; 3]> {
        s.plain
            .vertices
            .iter()
            .chain(s.textured.values().flat_map(|m| m.vertices.iter()))
            .map(|v| v.pos)
            .collect()
    }

    #[test]
    fn a_stale_module_is_drawn_as_boxes_for_the_maps_blocks() {
        let w = WorldMap::from_record(&map("wall_gone"));
        let p = &w.modules[0];
        // the block at cell (2, 1) is the node's south-east one, low slab
        assert_eq!(
            look(&w, &content(), p, &Models::new()),
            Look::Boxes(0b0000_1000)
        );
        let scene = modules(&w, &content(), 1.0, &Models::new());
        assert_eq!(scene.plain.vertices.len(), 24, "one box, six faces");
        let (lo, hi) = scene.plain.vertices.iter().fold(
            (Vec3::splat(f32::MAX), Vec3::splat(f32::MIN)),
            |(lo, hi), v| (lo.min(v.pos.into()), hi.max(v.pos.into())),
        );
        // the cube's south-east low eighth: x 2 to 2.5, z 1 to 1.5, y 0.5 to 1
        assert_eq!(
            (lo, hi),
            (Vec3::new(2.0, 0.5, 1.0), Vec3::new(2.5, 1.0, 1.5))
        );
        // no block round the node: nothing to draw, still no crash
        let mut bare = map("wall_gone");
        bare.blocks.clear();
        bare.wfc.clear();
        assert!(modules(
            &WorldMap::from_record(&bare),
            &content(),
            1.0,
            &Models::new()
        )
        .is_empty());
        // off the volume layer a stale id draws nothing
        let mut rail = map("rail_gone");
        rail.modules[0].layer = ModuleLayer::Stroke;
        assert!(modules(
            &WorldMap::from_record(&rail),
            &content(),
            1.0,
            &Models::new()
        )
        .is_empty());
    }

    #[test]
    fn a_module_without_its_model_is_drawn_as_boxes_as_laid() {
        let w = WorldMap::from_record(&map("wall_outer_corner"));
        assert_eq!(
            look(&w, &content(), &w.modules[0], &Models::new()),
            Look::Boxes(0b0000_1000)
        );
        // turned once, the south-east block is the south-west one; mirrored first (to the
        // south-west), then turned, the north-west one
        assert_eq!(
            look(
                &w,
                &content(),
                &put("wall_outer_corner", [2, 1], 0, 1, false),
                &Models::new()
            ),
            Look::Boxes(0b0000_0100)
        );
        assert_eq!(
            look(
                &w,
                &content(),
                &put("wall_outer_corner", [2, 1], 0, 1, true),
                &Models::new()
            ),
            Look::Boxes(0b0000_0001)
        );
        // air and solid draw nothing
        let mut c = content();
        c.modules.put(
            Module {
                id: "air".into(),
                mesh: String::new(),
                occupancy: Some(Occupancy {
                    low: "0000".into(),
                    high: "0000".into(),
                }),
                ..Default::default()
            },
            Space::Content,
        );
        assert_eq!(
            look(&w, &c, &put("air", [1, 1], 0, 0, false), &Models::new()),
            Look::Nothing
        );
    }

    #[test]
    fn a_module_with_its_model_is_drawn_turned_and_mirrored_at_its_node() {
        let w = WorldMap::from_record(&map("wall_outer_corner"));
        let mut part = Mesh::default();
        // a marker a quarter cell east of the model's middle
        part.tri(
            Vec3::new(0.25, 0.0, 0.0),
            Vec3::new(0.25, 0.1, 0.0),
            Vec3::new(0.25, 0.0, 0.1),
            PLAIN,
        );
        let mut models = Models::new();
        models.insert(
            model_key("wall_outer_corner"),
            Model {
                scene: part.into(),
                ..Default::default()
            },
        );
        assert_eq!(look(&w, &content(), &w.modules[0], &models), Look::Model);
        let at = |turn: u8, flip: bool| {
            let mut w = w.clone();
            w.modules = vec![put("wall_outer_corner", [2, 1], 0, turn, flip)];
            let s = modules(&w, &content(), 2.0, &models);
            let p = s.plain.vertices[0].pos;
            (
                (p[0] * 100.0).round() / 100.0,
                p[1],
                (p[2] * 100.0).round() / 100.0,
            )
        };
        // the node's middle is (2, 2, 1) with levels 2 high; east of it, then turned clockwise to
        // the south, and mirrored to the west
        assert_eq!(at(0, false), (2.25, 2.0, 1.0));
        assert_eq!(at(1, false), (2.0, 2.0, 1.25));
        assert_eq!(at(0, true), (1.75, 2.0, 1.0));
    }

    /// `v` is a marker: a map laid with another solver version reads and draws the same, and
    /// keeps the number it had.
    #[test]
    fn the_wfc_version_changes_nothing_on_load() {
        let one = map("wall_outer_corner");
        let mut seven = one.clone();
        seven.wfc.insert("volume".into(), Wfc { seed: 7, v: 7 });
        let (a, b) = (WorldMap::from_record(&one), WorldMap::from_record(&seven));
        assert_eq!(a.modules, b.modules);
        assert_eq!(
            positions(&modules(&a, &content(), 1.0, &Models::new())),
            positions(&modules(&b, &content(), 1.0, &Models::new()))
        );
        assert_eq!(b.to_record().wfc["volume"], Wfc { seed: 7, v: 7 });
    }

    /// The editor's map keeps the lists: read and saved, as rows and as chunks, the same text.
    #[test]
    fn a_map_read_and_saved_again_keeps_its_lists() {
        let mut m = map("wall_outer_corner");
        m.strokes = vec![content::Stroke {
            style: "path".into(),
            points: vec![[1, 1], [7, 1]],
            ..Default::default()
        }];
        m.wfc.insert("stroke".into(), Wfc { seed: 3, v: 1 });
        let rows = m.with_rows(&m.cells(&[]));
        let w = WorldMap::from_record(&rows);
        assert_eq!(content::to_text(&w.to_record()), content::to_text(&rows));
        let (header, chunks) = Map {
            chunk: 8,
            ..rows.clone()
        }
        .with_chunks(&rows.cells(&[]));
        let w = WorldMap::from_chunks(&header, &chunks);
        let (h2, c2) = w.records();
        assert_eq!(
            (
                content::to_text(&h2),
                c2.iter().map(content::to_text).collect::<Vec<_>>()
            ),
            (
                content::to_text(&header),
                chunks.iter().map(content::to_text).collect::<Vec<_>>()
            )
        );
        assert_eq!(
            (w.blocks.len(), w.strokes.len(), w.modules.len(), h2.format),
            (1, 1, 1, content::WFC_FORMAT)
        );
    }

    /// The kit's meshes (`tools/blender/make_block_kit.py`) load, each inside its node's cube:
    /// on the cube's walls only where its blocks are (so it meets any neighbour, whose piece
    /// carries the same blocks on), inside its blocks everywhere else but clear of the walls (a
    /// chimney rising from a roof), and no face on a wall (the block's inner faces merged, not a
    /// box per block), within a triangle budget.
    #[test]
    fn the_kits_meshes_load_inside_their_blocks() {
        let root = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."));
        let content = content::disk::load(root);
        let half = content.world().level_height() as f32 / 2.0;
        let size = Vec3::new(0.5, half, 0.5);
        let eps = 1e-4;
        let mut seen = 0;
        for m in content.modules.iter().filter(|m| !m.mesh.is_empty() && m.layer == ModuleLayer::Volume) {
            let bytes = std::fs::read(root.join("content/assets").join(&m.mesh)).unwrap();
            let model = crate::gltf_in::load_model(&bytes, &model_key(&m.id)).unwrap();
            let code = occupancy_code(m).unwrap();
            // in a filled block: bit `slab * 4 + place`, places nw, ne, sw, se
            let in_blocks = |p: Vec3| {
                (0..8).filter(|b| code >> b & 1 == 1).any(|b| {
                    let lo = Vec3::new(if b % 2 == 0 { -0.5 } else { 0.0 }, if b < 4 { -half } else { 0.0 }, if b % 4 < 2 { -0.5 } else { 0.0 });
                    p.cmpge(lo - eps).all() && p.cmple(lo + size + eps).all()
                })
            };
            let on_wall = |p: Vec3| (p.abs() - size).abs().min_element() < eps;
            let mut tris = 0;
            for mesh in std::iter::once(&model.scene.plain).chain(model.scene.textured.values()) {
                for v in &mesh.vertices {
                    let p = Vec3::from(v.pos);
                    assert!(p.abs().cmple(size + eps).all(), "{}: {p} out of its cube", m.id);
                    if on_wall(p) {
                        assert!(in_blocks(p), "{}: {p} on a wall, off its blocks", m.id);
                    } else {
                        assert!(in_blocks(p) || (p.abs() - size).abs().min_element() > 0.1, "{}: {p} off its blocks, near a wall", m.id);
                    }
                }
                for t in mesh.indices.chunks(3) {
                    let ps: Vec<Vec3> = t.iter().map(|&i| Vec3::from(mesh.vertices[i as usize].pos)).collect();
                    let flat_on_wall = (0..3).any(|a| ps.iter().all(|p| (p[a].abs() - size[a]).abs() < eps) && ps.iter().all(|p| (p[a] - ps[0][a]).abs() < eps));
                    assert!(!flat_on_wall, "{}: a face on its cube's wall {ps:?}", m.id);
                    tris += 1;
                }
            }
            assert!(tris > 0 && tris <= 1500, "{}: {tris} triangles", m.id);
            seen += 1;
        }
        // the sample kit's 7 and the starter house kit's 56 (48 plain, 8 house pieces)
        assert!(seen >= 63, "the kit's meshes: {seen}");
    }

    /// Drawing what's laid lays nothing: no solver, no kit, here or where a map is read.
    #[test]
    fn drawing_and_reading_a_map_never_solve() {
        // (the names pieced together, or this test would find itself)
        let names = [
            ["wfc", "::"].concat(),
            ["kit", "::"].concat(),
            ["Problem", "::"].concat(),
            [".sol", "ve("].concat(),
        ];
        for (file, text) in [
            ("laid.rs", include_str!("laid.rs")),
            ("lib.rs", include_str!("lib.rs")),
            // the game's play path: drawing the stream, loading models, walking
            ("stream.rs", include_str!("../../game/src/mapedit/stream.rs")),
            ("models.rs", include_str!("../../game/src/mapedit/models.rs")),
            ("walk.rs", include_str!("../../game/src/mapedit/walk.rs")),
            ("mesh.rs", include_str!("mesh.rs")),
        ] {
            let body = text.split("#[cfg(test)]").next().unwrap();
            for name in &names {
                assert!(!body.contains(name.as_str()), "{file} calls {name}");
            }
        }
    }
}
