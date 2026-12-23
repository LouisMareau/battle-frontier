//! The ghost: what a click of the build tools will do, shown at the pointer before it's done.
//! `ghost_for` gives it for one place (Walls, Floor, Roof, Erase): the cells it covers, those the
//! click would refuse and why, from the very checks the click makes (`WorldMap::can_add`,
//! `can_remove`), so the ghost is red exactly where a click changes nothing. During a gesture it
//! holds all the gesture plans (`planned_by`: the footprint, the raised tops, the run), asked
//! of the map as it is, since a gesture changes nothing till it's let go. The Build tool's
//! toolbar calls it with its active place (Walls and Pin are Walls), and the Ground tool's
//! Floors brush is Floor. Floor asks
//! `WorldMap::can_floor` as the brush does and shows the tile itself on each cell the click
//! lays (amber on those a no-flooring brush takes up); Roof shows the next piece that fits the
//! node under the pointer (`roof_next`). It's drawn see-through in the renderer's fade pass
//! (toon-lit, depth-tested: `extra_batches`): Walls and Erase a box a cell and slab, blue for
//! Walls, amber for Erase (stronger, with an opaque amber frame on its edges, so it reads over
//! white walls); Floor the tiles themselves; Roof the next piece's shape in ghost blue, not its
//! own colours (over the piece laid there, in the same colours, it wouldn't show); red where
//! refused. A Walls block that would hang more than a cell past the nearest held one of its slab
//! (`hang`) is amber, and put all the same: a hint, not a refusal, the status line saying how far.
//! It appears at once and fades out over `GHOST_FADE_S` once gone; the fade's mesh is made again
//! only when the ghost or its alpha changed. The status line says the pointer's refusal while
//! hovering, and the checks read it (`ghost`, `ghostalpha`). Doors and windows shows the door or
//! window a click puts (or the drag moves) at the pointer (`OpeningTool::aim`), with its hole cut
//! out of copies of the two or three wall pieces round it, so the map's own pieces are cut only
//! once it's put; red, and said in the status line (`openings_says`), where `WorldMap::can_open`
//! refuses it.

use content::{Level, WallOpening};
use glam::Vec3;
use world::mesh::{Mesh, Scene};
use world::NoBlock;

use super::blocks::{roof_fits, roof_next, BuildPlace, Gesture, NOT_A_BLOCK};
use super::floors::{set_tiles, NONE, SET};
use super::{MapEditor, Tool};

/// How long a ghost takes to fade out once the pointer, the tool or the place leaves it (under
/// the editor's 0.3 s for its tweens); it appears at once.
pub(super) const GHOST_FADE_S: f64 = 0.15;
/// How see-through a Walls ghost is, fully shown.
pub(super) const GHOST_ALPHA: f32 = 0.45;
/// How see-through a Floor ghost (the tile itself) or a Doors and windows one is, fully shown.
pub(super) const PIECE_ALPHA: f32 = 0.5;
/// How see-through a Roof ghost (the next piece in ghost blue) is, fully shown: less than a
/// Floor one, as ghost blue over the kit's white walls is a pale tint (at `PIECE_ALPHA` it read
/// as a faint grey box).
pub(super) const ROOF_ALPHA: f32 = 0.65;
/// Why Roof can't change the piece on a node.
pub(super) const NO_OTHER_PIECE: &str = "no other piece fits here";
/// Walls: blocks to come.
pub(super) const GHOST_BLUE: [f32; 3] = [0.45, 0.85, 1.0];
/// Erase: blocks to go, as Dig's outline.
pub(super) const GHOST_AMBER: [f32; 3] = [1.0, 0.8, 0.4];
/// A cell the click refuses.
pub(super) const GHOST_RED: [f32; 3] = [0.9, 0.06, 0.05];
/// How see-through a refused Walls or Erase box is, fully shown: less than the others, so its
/// red still reads as red over the grass once toon-lit (at `GHOST_ALPHA` it mixed to a tan).
pub(super) const REFUSED_ALPHA: f32 = 0.8;
/// How see-through an Erase box is, fully shown: less than a Walls one, so its amber reads over
/// the kit's white walls (at `GHOST_ALPHA` it was a faint yellow square).
pub(super) const ERASE_ALPHA: f32 = 0.6;
/// How far a ghost's box stands out of its cell and slab, so it wraps a block there (Erase, or
/// one a drag has just put) rather than fighting it for the same faces.
const GHOST_PAD: f32 = 0.03;
/// How thick the bars of an Erase box's edge frame are, in cells: as wide as Dig's outline.
const FRAME_BAR: f32 = 0.08;

/// The 12 edges of the box `lo`..`hi` as thin bars `FRAME_BAR` thick, centred on them.
fn edge_frame(m: &mut Mesh, lo: Vec3, hi: Vec3, c: [f32; 4]) {
    let h = FRAME_BAR / 2.0;
    for along in 0..3 {
        let (b, d) = ((along + 1) % 3, (along + 2) % 3);
        for (pb, pd) in [(lo[b], lo[d]), (hi[b], lo[d]), (lo[b], hi[d]), (hi[b], hi[d])] {
            let (mut a0, mut a1) = (lo - Vec3::splat(h), hi + Vec3::splat(h));
            (a0[b], a1[b], a0[d], a1[d]) = (pb - h, pb + h, pd - h, pd + h);
            world::buildings::aabb(m, a0, a1, c);
        }
    }
}

/// The ghost as drawn: what's shown and how much (fading out once it's gone).
#[derive(Default)]
pub(super) struct Drawn {
    pub ghost: Option<Ghost>,
    /// 1 shown, down to 0 as it fades out
    pub alpha: f32,
    /// when it began to fade (ms)
    pub gone_at: Option<f64>,
}

/// What a ghost shows: the build mode's places.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum GhostKind {
    /// blocks put: one at the face under the pointer, or a run
    Walls,
    /// floor tiles laid (or taken up)
    Floor,
    /// the next roof piece
    Roof,
    /// blocks taken out
    Erase,
    /// a door or window put on a wall face (or moved)
    Openings,
}

impl GhostKind {
    /// Its name in the `ghost` hook.
    pub fn key(self) -> &'static str {
        match self {
            GhostKind::Walls => "walls",
            GhostKind::Floor => "floor",
            GhostKind::Roof => "roof",
            GhostKind::Erase => "erase",
            GhostKind::Openings => "openings",
        }
    }
}

/// What a click (or the drag so far) will do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Ghost {
    pub kind: GhostKind,
    /// every cell and slab it covers, the pointer's first, refused ones too
    pub cells: Vec<(i32, i32, Level)>,
    /// those of `cells` the click refuses, with why
    pub refused: Vec<((i32, i32, Level), Refusal)>,
    /// why the pointer's own place is refused, in the editor's words (none when it's fine)
    pub reason: Option<&'static str>,
    /// Floor and Roof: what a cell gets (a node, for Roof): the prop or module id, its turn and
    /// flip; for flooring taken up, the tile that goes
    pub pieces: Vec<Piece>,
    /// Floor: the cells whose flooring the click takes up
    pub taken: Vec<(i32, i32, Level)>,
    /// Walls: those of `cells` the click puts (none refused) that hang more than one cell past
    /// the nearest held one of their slab, and how far (`hang`; none: nothing holds them there);
    /// shown amber, and put all the same
    pub amber: Vec<((i32, i32, Level), Option<u32>)>,
    /// Doors and windows: the door or window a click puts or the drag moves, where it goes (its
    /// face cell and slab are `cells`' one)
    pub opening: Option<WallOpening>,
}

/// A piece a ghost shows on a cell: the cell, the prop or module id, its turn and flip.
pub(super) type Piece = ((i32, i32, Level), String, u8, bool);

/// Why a click refuses a cell: a block's reason, or the floor's or the roof's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Refusal {
    Block(NoBlock),
    Says(&'static str),
}

impl Refusal {
    pub fn why(self) -> &'static str {
        match self {
            Refusal::Block(no) => no.why(),
            Refusal::Says(why) => why,
        }
    }
}

impl Ghost {
    /// The `ghost` hook: `<kind>|<x,z,s;…>|<refused x,z,s;…>|<amber x,z,s;…>`.
    pub fn hook(&self) -> String {
        let list = |cells: &mut dyn Iterator<Item = &(i32, i32, Level)>| cells.map(|(x, z, s)| format!("{x},{z},{s}")).collect::<Vec<_>>().join(";");
        let (cells, refused, amber) = (list(&mut self.cells.iter()), list(&mut self.refused.iter().map(|(c, _)| c)), list(&mut self.amber.iter().map(|(c, _)| c)));
        format!("{}|{cells}|{refused}|{amber}", self.kind.key())
    }
}

/// How many cells a block put at `(x, z, s)` hangs past the nearest held one of its slab,
/// going side to side through that slab's blocks and the ghost's own `cells` (those it puts):
/// 0 when it's held itself, by a block or the ground under it (or ground in its slab, a
/// cliff's face), none when nothing in its slab is. Asks nothing of `add_block`: a hanging
/// block is allowed, only hinted at.
fn hang(map: &world::WorldMap, (x, z, s): (i32, i32, Level), cells: &[(i32, i32, Level)]) -> Option<u32> {
    let held = |x, z| map.solid(x, z, s) || map.solid(x, z, s - 1) || map.block_at(x, z, s - 1).is_some() || cells.contains(&(x, z, s - 1));
    let mass = |x, z| map.solid(x, z, s) || map.block_at(x, z, s).is_some() || cells.contains(&(x, z, s));
    let mut seen = std::collections::HashSet::from([(x, z)]);
    let (mut ring, mut n) = (vec![(x, z)], 0);
    loop {
        if ring.iter().any(|&(x, z)| held(x, z)) {
            return Some(n);
        }
        ring = ring.iter().flat_map(|&(x, z)| [(x + 1, z), (x - 1, z), (x, z + 1), (x, z - 1)]).filter(|&(x, z)| mass(x, z) && seen.insert((x, z))).collect();
        if ring.is_empty() {
            return None;
        }
        n += 1;
    }
}

/// The triangles of `m` that lie along a wall facing `out` (their normal within about 25° of
/// it, either way): where a Doors and windows ghost shows its cut.
fn along_wall(m: &Mesh, out: Vec3) -> Mesh {
    let mut keep = Mesh { vertices: m.vertices.clone(), indices: vec![] };
    for t in m.indices.as_chunks::<3>().0 {
        let [a, b, c] = t.map(|i| Vec3::from(m.vertices[i as usize].pos));
        if (b - a).cross(c - a).normalize_or_zero().dot(out).abs() > 0.9 {
            keep.indices.extend_from_slice(t);
        }
    }
    keep
}

impl MapEditor {
    /// The ghost of `kind` at the pointer (and all the gesture under way plans), or none when
    /// the pointer isn't on the map and no gesture is under way.
    pub(super) fn ghost_for(&self, kind: GhostKind) -> Option<Ghost> {
        let remove = match kind {
            GhostKind::Walls => false,
            GhostKind::Erase => true,
            GhostKind::Floor => return self.floor_ghost(),
            GhostKind::Roof => return self.roof_ghost(),
            GhostKind::Openings => return self.openings_ghost(),
        };
        // a gesture changes nothing till it's let go, so the map as it is is what it's asked of
        let was = &self.map;
        let ask = |&(x, z, s): &(i32, i32, Level)| match remove {
            true => was.can_remove(x, z, s, &self.content),
            false => was.can_add(x, z, s, self.min_level, self.max_level, &self.content),
        };
        let pointer = self.blocks.hit.and_then(|h| h.target(remove));
        // the gesture's plan (of this kind: Pin's shows the pointer's place only), the pointer's
        // place first
        let gesture = self.blocks.gesture.as_ref().filter(|g| !matches!(g, Gesture::Pin { .. }) && matches!(g, Gesture::Erase { .. }) == remove);
        let mut cells = match gesture {
            Some(g) => self.planned_by(g),
            None => {
                self.blocks.hit?;
                pointer.into_iter().collect()
            }
        };
        if let Some(i) = pointer.and_then(|p| cells.iter().position(|&c| c == p)).filter(|&i| i > 0) {
            let p = cells.remove(i);
            cells.insert(0, p);
        }
        let refused: Vec<_> = cells.iter().filter_map(|c| ask(c).err().map(|no| (*c, Refusal::Block(no)))).collect();
        let reason = match pointer {
            Some(c) => ask(&c).err().map(NoBlock::why),
            None if remove => Some(NOT_A_BLOCK),
            None => Some(NoBlock::Beyond.why()),
        };
        // Walls: the blocks put that hang more than a cell past their support (red wins)
        let mut amber = vec![];
        if !remove {
            let put: Vec<_> = cells.iter().copied().filter(|c| !refused.iter().any(|(r, _)| r == c)).collect();
            amber = put.iter().map(|&c| (c, hang(was, c, &put))).filter(|(_, n)| !matches!(n, Some(0 | 1))).collect();
        }
        Some(Ghost { kind, cells, refused, reason, pieces: vec![], taken: vec![], amber, opening: None })
    }

    /// The Doors and windows ghost: the door or window a click puts (or the drag under way
    /// moves) where the pointer is (`OpeningTool::aim`), on the face cell and slab it's named
    /// by; red with `NoOpening`'s why where `can_open` refuses it. None off any wall.
    fn openings_ghost(&self) -> Option<Ghost> {
        let (o, ok) = self.blocks.opening.aim.clone()?;
        let cell = (o.at[0], o.at[1], o.slab);
        let refused: Vec<_> = ok.err().map(|no| (cell, Refusal::Says(no.why()))).into_iter().collect();
        let reason = refused.first().map(|(_, r)| r.why());
        Some(Ghost { kind: GhostKind::Openings, cells: vec![cell], refused, reason, pieces: vec![], taken: vec![], amber: vec![], opening: Some(o) })
    }

    /// The Floors brush's ghost: the brush's cells round the one under the pointer and where
    /// the symmetry puts them again, as a click lays them, each asked `can_floor` as the click
    /// is (those off the map refused). A tile brush shows its tile, turned and flipped; a set
    /// shows its first tile (the click picks the one that fits); the no-flooring brush shows the
    /// tiles that go. None while the symmetry's centre is being picked.
    fn floor_ghost(&self) -> Option<Ghost> {
        let f = &self.floorer;
        let centre = self.ground_hit.filter(|_| !f.mirror.picking)?;
        let tile = match f.brush.strip_prefix(SET) {
            Some(set) => set_tiles(&self.content, set).first().map(|t| (t.0.clone(), 0, false)),
            None if f.brush == NONE => None,
            None => Some((f.brush.clone(), f.turn, f.flip)),
        };
        let (turn, flip) = tile.as_ref().map_or((0, false), |t| (t.1, t.2));
        let mut g = Ghost { kind: GhostKind::Floor, cells: vec![], refused: vec![], reason: None, pieces: vec![], taken: vec![], amber: vec![], opening: None };
        let b = self.brush;
        for c in (-b..=b).flat_map(|dz| (-b..=b).map(move |dx| (centre.0 + dx, centre.1 + dz))) {
            for ((x, z), turn, flip) in f.mirror.places(None, c, turn, flip) {
                let cell = (x, z, self.map.ground_at(x, z).unwrap_or(0));
                if g.cells.contains(&cell) {
                    continue;
                }
                if let Err(why) = self.map.can_floor(x, z, &self.content) {
                    g.cells.push(cell);
                    g.refused.push((cell, Refusal::Says(why)));
                } else if let Some((id, _, _)) = &tile {
                    g.cells.push(cell);
                    g.pieces.push((cell, id.clone(), turn, flip));
                } else if let Some(t) = self.map.floor_at(x, z) {
                    g.cells.push(cell);
                    g.taken.push(cell);
                    g.pieces.push((cell, t.tile.clone(), t.turn, t.flip));
                }
            }
        }
        // the pointer's own cell first, as every ghost lists it
        if let Some(i) = g.cells.iter().position(|c| (c.0, c.1) == centre) {
            let c = g.cells.remove(i);
            g.cells.insert(0, c);
        }
        g.reason = g.refused.iter().find(|(c, _)| (c.0, c.1) == centre).map(|(_, r)| r.why());
        Some(g)
    }

    /// The Roof ghost: the next piece Roof offers at the node under the pointer (`roof_target`,
    /// `roof_next`, the click's own list), red when it offers no other piece there.
    fn roof_ghost(&self) -> Option<Ghost> {
        let node = self.roof_target()?;
        let kit = self.volume_kit()?;
        let cell = (node.at[0], node.at[1], node.slab);
        let mut g = Ghost { kind: GhostKind::Roof, cells: vec![cell], refused: vec![], reason: None, pieces: vec![], taken: vec![], amber: vec![], opening: None };
        if let Some((id, turn, flip)) = roof_next(&kit, &self.content, &self.map, node) {
            g.pieces.push((cell, id, turn, flip));
        }
        if roof_fits(&kit, &self.content, &self.map, node).len() <= 1 {
            g.refused.push((cell, Refusal::Says(NO_OTHER_PIECE)));
            g.reason = Some(NO_OTHER_PIECE);
        }
        Some(g)
    }

    /// What the Build tool's place shows: Walls and Pin are Walls, Erase is Erase, Floor, Roof
    /// and Doors and windows their own.
    pub(super) fn blocks_place(&self) -> Option<GhostKind> {
        match self.blocks.place {
            BuildPlace::Walls => Some(GhostKind::Walls),
            BuildPlace::Erase => Some(GhostKind::Erase),
            BuildPlace::Floor => Some(GhostKind::Floor),
            BuildPlace::Roof => Some(GhostKind::Roof),
            BuildPlace::Openings => Some(GhostKind::Openings),
        }
    }

    /// The ghost of the build tool in hand, if any: the Build tool's place (no old-style
    /// building open), or the Floors brush's.
    pub(super) fn blocks_ghost(&self) -> Option<Ghost> {
        match self.tool {
            Tool::Build if self.draft.is_none() => self.blocks_place().and_then(|kind| self.ghost_for(kind)),
            Tool::Ground if self.floorer.on => self.ghost_for(GhostKind::Floor),
            _ => None,
        }
    }

    /// The ghost drawn this frame, from the one of the tool in hand: a new one is shown at once,
    /// one gone fades out over `GHOST_FADE_S`. Asks for the fade's mesh to be made again
    /// (`extra_changed`) only when what's drawn changed.
    pub(super) fn ghost_tick(&mut self, now: f64) {
        let live = if self.play { None } else { self.blocks_ghost() };
        let d = &mut self.blocks.drawn;
        let changed = match live {
            Some(g) => {
                let changed = d.ghost.as_ref() != Some(&g) || d.alpha != 1.0;
                (d.ghost, d.alpha, d.gone_at) = (Some(g), 1.0, None);
                changed
            }
            None if d.ghost.is_some() => {
                let t0 = *d.gone_at.get_or_insert(now);
                d.alpha = (1.0 - (now - t0) / (GHOST_FADE_S * 1000.0)).clamp(0.0, 1.0) as f32;
                if d.alpha <= 0.0 {
                    (d.ghost, d.alpha, d.gone_at) = (None, 0.0, None);
                }
                true
            }
            None => false,
        };
        self.extra_changed |= changed;
    }

    /// The drawn ghost's fade batches, keyed for the renderer: the plain part under `GHOST`, a
    /// textured one under `GHOST` and its texture's key (`render::scene::ghost_key`); none when
    /// nothing's drawn.
    pub(super) fn ghost_batches(&self) -> Vec<(String, Mesh)> {
        let Some(s) = self.ghost_scene() else { return vec![] };
        let mut out = vec![];
        if !s.plain.indices.is_empty() {
            out.push((render::scene::GHOST.to_string(), s.plain));
        }
        out.extend(s.textured.into_iter().map(|(k, m)| (render::scene::ghost_key(&k), m)));
        out
    }

    /// The drawn ghost, toon-lit at its alpha: Walls and Erase a box a cell and slab, its
    /// colour by kind, Erase's with an edge frame; Floor the tiles themselves (amber where
    /// flooring is taken up), with a thin box on a refused floor cell; Roof the next piece's
    /// shape in ghost blue; Doors and windows the cut wall round the door or window and what its
    /// hole holds; red where refused. None when nothing's drawn.
    pub(super) fn ghost_scene(&self) -> Option<Scene> {
        let d = &self.blocks.drawn;
        let g = d.ghost.as_ref().filter(|g| !g.cells.is_empty() && d.alpha > 0.0)?;
        let mut s = match g.kind {
            GhostKind::Walls | GhostKind::Erase => Scene { plain: self.ghost_boxes(g, d.alpha), ..Default::default() },
            GhostKind::Floor => self.ghost_pieces(g, PIECE_ALPHA * d.alpha),
            GhostKind::Roof => self.ghost_pieces(g, ROOF_ALPHA * d.alpha),
            GhostKind::Openings => self.opening_ghost_scene(g, PIECE_ALPHA * d.alpha),
        };
        s.make_toon();
        Some(s)
    }

    /// A Doors and windows ghost, see-through at `a`: the volume pieces round the opening (those
    /// whose cube its box reaches: two or three along the wall, a slab or two high) with its
    /// hole cut out of their copies only, the map's own pieces left as they are till it's put;
    /// of those copies only the faces along its wall, `GHOST_PAD` out of the real ones so they
    /// don't fight them, blue (red where refused), so the cut reads as the clear rectangle in
    /// them; and what the hole holds (`laid::hole_scene`: the reveal and the door or window
    /// standing on the face), in its own colours (red where refused).
    fn opening_ghost_scene(&self, g: &Ghost, a: f32) -> Scene {
        let lh = self.level_height;
        let Some(hole) = g.opening.as_ref().and_then(|o| world::laid::Hole::of(o, &self.content, lh)) else { return Scene::default() };
        let red = !g.refused.is_empty();
        let mut near = Scene::default();
        for p in self.map.modules.iter().filter(|p| p.layer == content::ModuleLayer::Volume && hole.meets(world::laid::piece_cube(p, lh))) {
            let centre = world::laid::node_centre(p, lh);
            match world::laid::look(&self.map, &self.content, p, &self.models) {
                world::laid::Look::Model => {
                    if let Some(m) = self.models.get(&world::laid::model_key(&p.module)) {
                        near.append(&m.scene, world::mesh::tile_placement(centre, p.turn % 4, p.flip));
                    }
                }
                world::laid::Look::Boxes(code) => near.plain.append(&world::laid::boxes(code, centre, lh), glam::Mat4::IDENTITY),
                world::laid::Look::Nothing => {}
            }
        }
        let cut = world::laid::clip_scene(&near, &[&hole]);
        let rgb = if red { GHOST_RED } else { GHOST_BLUE };
        let mut wall = Mesh::default();
        for m in std::iter::once(&cut.plain).chain(cut.textured.values()) {
            wall.append(&along_wall(m, hole.out), glam::Mat4::from_translation(hole.out * GHOST_PAD));
        }
        for v in &mut wall.vertices {
            (v.color, v.uv) = ([rgb[0], rgb[1], rgb[2], a], [0.0; 2]);
        }
        let mut out = Scene { plain: wall, ..Default::default() };
        let mut held = world::laid::hole_scene(&hole, &self.content, &self.models);
        for v in held.plain.vertices.iter_mut().chain(held.textured.values_mut().flat_map(|m| m.vertices.iter_mut())) {
            if red {
                v.color[..3].copy_from_slice(&GHOST_RED);
            }
            v.color[3] = a;
        }
        out.append(&held, glam::Mat4::IDENTITY);
        out
    }

    /// The pieces of a Floor or Roof ghost, see-through at `a`: Floor's tiles in their own
    /// colours, Roof's piece one flat ghost-blue shape (its textures dropped).
    fn ghost_pieces(&self, g: &Ghost, a: f32) -> Scene {
        let lh = self.level_height;
        let red = |c: &(i32, i32, Level)| g.refused.iter().any(|(r, _)| r == c);
        let mut out = Scene::default();
        for (cell, id, turn, flip) in &g.pieces {
            let (x, z, l) = *cell;
            let place = |at: Vec3| world::mesh::tile_placement(at, *turn, *flip);
            let (mut piece, put) = match g.kind {
                // a little over the tile laid there, so it doesn't fight it for the same faces
                GhostKind::Floor => match self.content.props.get(id) {
                    Some(p) => (world::mesh::prop_scene(p, &self.models), place(Vec3::new(x as f32 + 0.5, l as f32 * lh + 0.02, z as f32 + 0.5))),
                    None => continue,
                },
                _ => {
                    let centre = Vec3::new(x as f32, (l as f32 + 1.0) * lh, z as f32);
                    let (shape, put) = match self.models.get(&world::laid::model_key(id)) {
                        Some(m) => (m.scene.clone(), place(centre)),
                        // no model: boxes for the blocks it fills, as the map draws it
                        None => {
                            let node = world::volume::DualNode { at: [x, z], slab: l };
                            (Scene { plain: world::laid::boxes(world::volume::code(&self.map, node), centre, lh), ..Default::default() }, glam::Mat4::IDENTITY)
                        }
                    };
                    // one flat see-through shape in ghost blue (red where refused), its facets
                    // still toon-shaded: in its own colours over the piece laid there it wouldn't show
                    let rgb = if red(cell) { GHOST_RED } else { GHOST_BLUE };
                    let mut flat = Mesh::default();
                    for m in std::iter::once(&shape.plain).chain(shape.textured.values()) {
                        flat.append(m, glam::Mat4::IDENTITY);
                    }
                    for v in &mut flat.vertices {
                        (v.color, v.uv) = ([rgb[0], rgb[1], rgb[2], a], [0.0; 2]);
                    }
                    (Scene { plain: flat, ..Default::default() }, put)
                }
            };
            let tint = if red(cell) {
                Some(GHOST_RED)
            } else {
                g.taken.contains(cell).then_some(GHOST_AMBER)
            };
            for v in piece.plain.vertices.iter_mut().chain(piece.textured.values_mut().flat_map(|m| m.vertices.iter_mut())) {
                if let Some(rgb) = tint {
                    v.color[..3].copy_from_slice(&rgb);
                }
                v.color[3] = a;
            }
            out.append(&piece, put);
        }
        // a refused floor cell: a thin red slab on its ground
        if g.kind == GhostKind::Floor {
            for &((x, z, l), _) in &g.refused {
                let lo = Vec3::new(x as f32, l as f32 * lh, z as f32);
                world::buildings::aabb(&mut out.plain, lo, lo + Vec3::new(1.0, 0.1, 1.0), [GHOST_RED[0], GHOST_RED[1], GHOST_RED[2], a]);
            }
        }
        out
    }

    /// The boxes of a Walls or Erase ghost, see-through at `GHOST_ALPHA` (Erase `ERASE_ALPHA`,
    /// `REFUSED_ALPHA` where refused) times `fade`. An Erase box has a frame on its 12 edges too,
    /// in its colour and opaque but for the fade, so it reads over the kit's white walls.
    fn ghost_boxes(&self, g: &Ghost, fade: f32) -> Mesh {
        let lh = self.level_height;
        let mut m = Mesh::default();
        for &(x, z, s) in &g.cells {
            let refused = g.refused.iter().any(|(c, _)| *c == (x, z, s));
            let rgb = match g.kind {
                _ if refused => GHOST_RED,
                GhostKind::Erase => GHOST_AMBER,
                _ if g.amber.iter().any(|(c, _)| *c == (x, z, s)) => GHOST_AMBER,
                _ => GHOST_BLUE,
            };
            let a = match g.kind {
                _ if refused => REFUSED_ALPHA,
                GhostKind::Erase => ERASE_ALPHA,
                _ => GHOST_ALPHA,
            } * fade;
            let lo = Vec3::new(x as f32, s as f32 * lh, z as f32);
            let (lo, hi) = (lo - Vec3::splat(GHOST_PAD), lo + Vec3::new(1.0, lh, 1.0) + Vec3::splat(GHOST_PAD));
            world::buildings::aabb(&mut m, lo, hi, [rgb[0], rgb[1], rgb[2], a]);
            if g.kind == GhostKind::Erase {
                edge_frame(&mut m, lo, hi, [rgb[0], rgb[1], rgb[2], fade]);
            }
        }
        m
    }

    /// While hovering (no stroke), the status line says why the place under the pointer is
    /// refused, as a click there would. It speaks only when the pointer moves to another face or
    /// the mode changes, so a click's own message stays till then; moving onto a place that's
    /// fine takes back what it said. A place that's allowed but hangs (amber) says how far, as a
    /// hint. Pin's clicks aren't refused this way: it says nothing.
    pub(super) fn ghost_says(&mut self) {
        let (erase, pinning) = (self.blocks.erase(), self.blocks.pinning());
        let key = self.blocks.hit.map(|h| (h, erase, pinning));
        if self.stroke || key == self.blocks.hover {
            return;
        }
        self.blocks.hover = key;
        let place = if erase { GhostKind::Erase } else { GhostKind::Walls };
        let g = self.ghost_for(place);
        let hangs = g.as_ref().and_then(|g| g.amber.iter().find(|(c, _)| g.cells.first() == Some(c))).map(|&(_, n)| n);
        let say = match (pinning, self.blocks.hit, g.and_then(|g| g.reason)) {
            (false, Some(hit), Some(why)) => Some(match hit.target(place == GhostKind::Erase) {
                Some((x, z, s)) => format!("Blocks: {x}, {z} level {s} not {}, {why}", if place == GhostKind::Erase { "taken out" } else { "added" }),
                None => format!("Blocks: {why}"),
            }),
            (false, Some(_), None) => hangs.map(|n| match n {
                Some(n) => format!("Blocks: this hangs {n} cells; a post or a deck under it?"),
                None => "Blocks: this hangs free; a post or a deck under it?".to_string(),
            }),
            _ => None,
        };
        match say {
            Some(say) => {
                self.status = say.clone();
                self.blocks.said = Some(say);
            }
            None => {
                if self.blocks.said.take().is_some_and(|said| said == self.status) {
                    self.status.clear();
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::blocks::tests::{blocks, click, down, editor, game_content, stroke};
    use super::super::blocks::Hit;
    use super::*;
    use content::{Actor, Building, Placed, Ramp};
    use world::NoDig;

    /// The blocks field with one of everything a block can't go on or by, in row 1: water
    /// (1, 1), a ramp (2, 1), a building (4, 1), the Abyss (6, 1), a barrel (8, 1) and a
    /// character (10, 1); blocks at (3, 5, 0) with someone on it and a stack of two at (5, 5);
    /// the world's levels -1 to 3.
    fn field() -> MapEditor {
        let mut c = game_content();
        c.terrains.put(content::Terrain { id: "pond".into(), pattern: "pond".into(), walk: "water".into(), ..Default::default() }, content::Space::Content);
        let mut ed = editor(c);
        let m = &mut ed.map;
        let pond = m.terrain_index("pond");
        let i = m.index(1, 1).unwrap();
        m.terrain[i] = pond;
        m.ramps.push(Ramp { at: [2, 1], ..Default::default() });
        m.buildings.push(Building { id: "hut".into(), at: [4, 1], level: 0, cells: vec!["#".into()], floors: vec![content::Floor::default()], ..Default::default() });
        let i = m.index(6, 1).unwrap();
        m.level[i] = content::ABYSS;
        m.props.push(Placed { prop: "barrel".into(), at: [8.5, 1.5], level: 0, turn: 0.0, scale: 1.0, offset: [0.0, 0.0], item: None });
        m.actors.push(Actor { id: "kid".into(), at: [10, 1], level: 0, ..Default::default() });
        for (x, z, s) in [(3, 5, 0), (5, 5, 0), (5, 5, 1)] {
            m.blocks.push(content::Block { at: [x, z], slab: s, style: String::new() });
        }
        m.blocks.sort_by_key(content::Block::key);
        m.actors.push(Actor { id: "cat".into(), at: [3, 5], level: 1, ..Default::default() });
        (ed.min_level, ed.max_level) = (-1, 3);
        ed
    }

    /// For every cell, slab and face, the ghost's refusal of the pointer's place is what
    /// `add_block` (Walls) or `remove_block` (Erase) does there on a copy, variant for variant;
    /// and every refusal the field holds turns up.
    #[test]
    fn the_ghost_refuses_exactly_what_the_click_refuses() {
        let mut ed = field();
        let mut seen = vec![];
        let faces = [[0, 1, 0], [1, 0, 0], [-1, 0, 0], [0, 0, 1], [0, 0, -1]];
        for x in 0..12 {
            for z in 0..10 {
                for s in -3..=4 {
                    for face in faces {
                        ed.blocks.hit = Some(Hit { at: (x, z, s), block: false, face });
                        let g = ed.ghost_for(GhostKind::Walls).unwrap();
                        let (bx, bz, bs) = ed.blocks.hit.unwrap().beside().unwrap();
                        let block = content::Block { at: [bx, bz], slab: bs, style: String::new() };
                        let click = ed.map.clone().add_block(block, ed.min_level, ed.max_level, &ed.content).map(|_| ());
                        assert_eq!(g.cells, [(bx, bz, bs)]);
                        assert_eq!(g.refused.first().map(|r| Err(r.1)).unwrap_or(Ok(())), click.map_err(Refusal::Block), "walls at {bx}, {bz}, {bs}");
                        assert_eq!(g.reason, click.err().map(NoBlock::why));
                        seen.push(click);
                    }
                    let block = ed.map.block_at(x, z, s).is_some();
                    ed.blocks.hit = Some(Hit { at: (x, z, s), block, face: [0, 1, 0] });
                    let g = ed.ghost_for(GhostKind::Erase).unwrap();
                    let click = ed.map.clone().remove_block(x, z, s, &ed.content).map(|_| ());
                    if block {
                        assert_eq!(g.cells, [(x, z, s)]);
                        assert_eq!(g.refused.first().map(|r| Err(r.1)).unwrap_or(Ok(())), click.map_err(Refusal::Block), "erase at {x}, {z}, {s}");
                        assert_eq!(g.reason, click.err().map(NoBlock::why));
                        seen.push(click);
                    } else {
                        // the ground: no block to take, and the click takes none
                        assert_eq!((g.cells.as_slice(), g.reason), (&[][..], Some(NOT_A_BLOCK)));
                        assert_eq!(click, Err(NoBlock::Empty));
                    }
                }
            }
        }
        for want in [
            Ok(()),
            Err(NoBlock::Cell(NoDig::Off)),
            Err(NoBlock::Cell(NoDig::Water)),
            Err(NoBlock::Cell(NoDig::Ramp)),
            Err(NoBlock::Cell(NoDig::Building)),
            Err(NoBlock::Cell(NoDig::Abyss)),
            Err(NoBlock::Ground),
            Err(NoBlock::Taken),
            Err(NoBlock::Beyond),
            Err(NoBlock::InTheWay),
            Err(NoBlock::StoodOn),
        ] {
            assert!(seen.contains(&want), "{want:?} never came up");
        }
        // no ground under the pointer: no Floor ghost
        assert_eq!(ed.ghost_for(GhostKind::Floor), None);
    }

    /// A drag over row 1 shows the whole run before it's let go, red on each refused cell; the
    /// blocks put are the run less those. A refused click changes nothing and makes no undo step.
    #[test]
    fn a_drag_shows_its_whole_run_and_refused_clicks_change_nothing() {
        let mut ed = field();
        let (o, d) = down(0, 1);
        ed.blocks_input(o, d, true, true, true);
        let (o, d) = down(11, 1);
        ed.blocks_input(o, d, true, false, true);
        let g = ed.blocks_ghost().unwrap();
        let mut cells = g.cells.clone();
        cells.sort();
        assert_eq!(cells, (0..12).map(|x| (x, 1, 0)).collect::<Vec<_>>(), "{g:?}");
        let refused: Vec<_> = g.refused.iter().map(|&((x, _, _), no)| (x, no)).collect();
        let in_the_way = Refusal::Block(NoBlock::InTheWay);
        let cell = |no| Refusal::Block(NoBlock::Cell(no));
        assert_eq!(refused, [(1, cell(NoDig::Water)), (2, cell(NoDig::Ramp)), (4, cell(NoDig::Building)), (6, cell(NoDig::Abyss)), (8, in_the_way), (10, in_the_way)]);
        ed.ghost_tick(0.0);
        crate::platform::clear_hooks();
        ed.blocks_hooks();
        // the pointer's place first, then the run in order
        assert_eq!(crate::platform::hook("ghost").as_deref(), Some("walls|11,1,0;0,1,0;1,1,0;2,1,0;3,1,0;4,1,0;5,1,0;6,1,0;7,1,0;8,1,0;9,1,0;10,1,0|1,1,0;2,1,0;4,1,0;6,1,0;8,1,0;10,1,0|"));
        assert_eq!(crate::platform::hook("ghostalpha").as_deref(), Some("1.00"));
        ed.blocks_stroke_ends();
        ed.stroke = false;
        ed.last_cell = None;
        let row: Vec<_> = blocks(&ed).into_iter().filter(|b| b.1 == 1).collect();
        assert_eq!(row, [(0, 1, 0), (3, 1, 0), (5, 1, 0), (7, 1, 0), (9, 1, 0), (11, 1, 0)]);
        // refused clicks: on water, and Erase on a block someone stands on
        let (before, steps) = (blocks(&ed), ed.undo.len());
        click(&mut ed, down(1, 1));
        ed.blocks.place = BuildPlace::Erase;
        click(&mut ed, down(3, 5));
        assert_eq!((blocks(&ed), ed.undo.len()), (before, steps));
        assert!(ed.status.ends_with("3, 5 level 0 not taken out, something stands on it"), "{}", ed.status);
        // off the map: no ghost
        ed.blocks.hit = None;
        // (the frames after it faded out)
        ed.ghost_tick(1.0);
        ed.ghost_tick(1000.0);
        crate::platform::clear_hooks();
        ed.blocks_hooks();
        assert_eq!((crate::platform::hook("ghost").as_deref(), crate::platform::hook("ghostalpha").as_deref()), (Some(""), Some("0.00")));
        // an Erase gesture takes nothing out till it's let go: the block it's on shows as going
        ed.blocks_input(down(5, 5).0, down(5, 5).1, true, true, true);
        assert!(ed.map.block_at(5, 5, 1).is_some());
        let g = ed.blocks_ghost().unwrap();
        assert_eq!((g.kind, g.cells.as_slice()), (GhostKind::Erase, &[(5, 5, 1)][..]));
        stroke(&mut ed, &[]);
    }

    /// Hovering a refused place says why in the status line, as the click would; a fine place
    /// takes it back; a click's own message stays while the pointer stays on its face.
    #[test]
    fn hovering_a_refused_place_says_why() {
        let mut ed = field();
        let hover = |ed: &mut MapEditor, x, z| {
            let (o, d) = down(x, z);
            ed.blocks_input(o, d, true, false, false);
        };
        hover(&mut ed, 1, 1);
        assert_eq!(ed.status, "Blocks: 1, 1 level 0 not added, no blocks on water");
        hover(&mut ed, 0, 0);
        assert_eq!(ed.status, "");
        hover(&mut ed, 8, 1);
        assert_eq!(ed.status, "Blocks: 8, 1 level 0 not added, something is in the way");
        // a click's message stays where it was made
        click(&mut ed, down(0, 3));
        let said = ed.status.clone();
        assert!(said.starts_with("Blocks: 0, 3 level 0 added"), "{said}");
        hover(&mut ed, 0, 3);
        assert_eq!(ed.status, said);
        hover(&mut ed, 0, 4);
        assert_eq!(ed.status, said, "a fine place takes back only what hovering said");
        // Erase on the ground; back to Walls on the stack's top, which is fine
        ed.blocks.place = BuildPlace::Erase;
        hover(&mut ed, 9, 9);
        assert_eq!(ed.status, "Blocks: that's the ground, not a block");
        ed.blocks.place = BuildPlace::Walls;
        hover(&mut ed, 5, 5);
        assert_eq!(ed.status, "");
    }

    /// The ghost's fade batch: a box of 24 corners a cell, blue where fine and red where refused,
    /// toon-lit at alpha 0.45 (Erase amber at 0.6 with an opaque edge frame); none without a hit.
    /// It's made again only when it changed, and fades out over 0.15 s once the pointer's gone. No
    /// flat quad.
    #[test]
    fn the_ghost_is_drawn_in_the_fade_pass_and_fades_out() {
        let mut ed = field();
        let ghost = |ed: &MapEditor| ed.extra_batches(ed.now).1.into_iter().find(|(k, _, _)| k == render::scene::GHOST);
        ed.ghost_tick(0.0);
        assert!(ghost(&ed).is_none(), "no hit, no ghost");
        // a drag over row 1, held: twelve boxes, six of them red
        let (o, d) = down(0, 1);
        ed.blocks_input(o, d, true, true, true);
        let (o, d) = down(11, 1);
        ed.blocks_input(o, d, true, false, true);
        ed.extra_changed = false;
        ed.ghost_tick(10.0);
        assert!(ed.extra_changed);
        let (_, verts, indices) = ghost(&ed).unwrap();
        assert_eq!((verts.len(), indices.len()), (12 * 24, 12 * 36));
        let rgb = |k: usize| [verts[k * 24].color[0], verts[k * 24].color[1], verts[k * 24].color[2]];
        let g = ed.blocks.drawn.ghost.clone().unwrap();
        for (k, c) in g.cells.iter().enumerate() {
            let refused = g.refused.iter().any(|(r, _)| r == c);
            assert_eq!(rgb(k), if refused { GHOST_RED } else { GHOST_BLUE }, "{c:?}");
            // a refused box less see-through, so its red reads over the grass
            assert!(verts[k * 24..(k + 1) * 24].iter().all(|v| v.color[3] == if refused { REFUSED_ALPHA } else { GHOST_ALPHA } && v.toon == 1.0), "{c:?}");
        }
        assert!(!g.refused.is_empty() && g.refused.len() < g.cells.len(), "the run mixes refused and fine cells");
        // the pointer's box: cell 11, 1 and slab 0, from the ground up one level, a little out
        let lh = ed.level_height;
        assert!(verts[..24].iter().all(|v| v.pos[1] == -GHOST_PAD || v.pos[1] == lh + GHOST_PAD), "{:?}", verts[0].pos);
        assert!(verts[..24].iter().all(|v| [11.0 - GHOST_PAD, 12.0 + GHOST_PAD].contains(&v.pos[0]) && [1.0 - GHOST_PAD, 2.0 + GHOST_PAD].contains(&v.pos[2])));
        // nothing changed: the fade's mesh isn't made again
        ed.extra_changed = false;
        ed.ghost_tick(20.0);
        assert!(!ed.extra_changed, "an idle frame makes no new mesh");
        // the flat quad is gone: nothing is marked, so no shape at all
        let mut shapes = vec![];
        ed.blocks_shapes(&mut shapes);
        assert!(shapes.is_empty());
        stroke(&mut ed, &[]);
        // Erase over the stack: an amber box at ERASE_ALPHA and a frame of 12 bars on its edges,
        // amber too (faces shaded: by hue) and opaque
        ed.blocks.place = BuildPlace::Erase;
        let (o, d) = down(5, 5);
        ed.blocks_input(o, d, true, false, false);
        ed.ghost_tick(30.0);
        let (_, verts, _) = ghost(&ed).unwrap();
        assert_eq!(verts.len(), 24 + 12 * 24);
        assert_eq!([verts[0].color[0], verts[0].color[1], verts[0].color[2]], GHOST_AMBER);
        let amber = |c: [f32; 4]| (c[1] / c[0] - GHOST_AMBER[1]).abs() < 1e-4 && (c[2] / c[0] - GHOST_AMBER[2]).abs() < 1e-4;
        assert!(verts.iter().all(|v| amber(v.color) && v.toon == 1.0), "amber by hue");
        assert!(verts[..24].iter().all(|v| v.color[3] == ERASE_ALPHA), "the fill");
        assert!(verts[24..].iter().all(|v| v.color[3] == 1.0), "the frame");
        // the frame's bars sit on the box's edges: each on two of its faces' planes at once
        let (lo, hi) = (Vec3::from(verts[..24].iter().fold([f32::MAX; 3], |m, v| [m[0].min(v.pos[0]), m[1].min(v.pos[1]), m[2].min(v.pos[2])])), Vec3::from(verts[..24].iter().fold([f32::MIN; 3], |m, v| [m[0].max(v.pos[0]), m[1].max(v.pos[1]), m[2].max(v.pos[2])])));
        for bar in verts[24..].chunks(24) {
            let mid = bar.iter().fold(Vec3::ZERO, |s, v| s + Vec3::from(v.pos)) / 24.0;
            let on = (0..3).filter(|&k| (mid[k] - lo[k]).abs() < 1e-4 || (mid[k] - hi[k]).abs() < 1e-4).count();
            assert_eq!(on, 2, "a bar on an edge: {mid:?} in {lo:?}..{hi:?}");
        }
        // the pointer leaves: it fades out over 0.15 s, its mesh made again each frame till gone
        ed.blocks.hit = None;
        ed.ghost_tick(100.0);
        assert_eq!(ed.blocks.drawn.alpha, 1.0);
        ed.extra_changed = false;
        ed.ghost_tick(175.0);
        assert!(ed.extra_changed);
        assert!((ed.blocks.drawn.alpha - 0.5).abs() < 1e-6);
        let (_, verts, _) = ghost(&ed).unwrap();
        assert!((verts[0].color[3] - ERASE_ALPHA * 0.5).abs() < 1e-6);
        assert!(verts[24..].iter().all(|v| (v.color[3] - 0.5).abs() < 1e-6), "the frame fades with it");
        crate::platform::clear_hooks();
        ed.blocks_hooks();
        assert_eq!((crate::platform::hook("ghost").as_deref(), crate::platform::hook("ghostalpha").as_deref()), (Some(""), Some("0.50")));
        ed.ghost_tick(250.0);
        assert!(ghost(&ed).is_none());
        assert_eq!(ed.blocks.drawn.alpha, 0.0);
        ed.extra_changed = false;
        ed.ghost_tick(260.0);
        assert!(!ed.extra_changed, "gone: nothing more to make");
        // back on the map: at once
        ed.blocks_input(o, d, true, false, false);
        ed.ghost_tick(270.0);
        assert_eq!(ed.blocks.drawn.alpha, 1.0);
        assert!(ghost(&ed).is_some());
    }

    /// The amber hint, on the stack at (5, 5) as a wall two high: a block one cell out from its
    /// top is held by it and blue; two cells out, with nothing under it, it's amber, the status
    /// line says how far it hangs and the click puts it all the same; one hanging as far over
    /// water is refused and stays red. With nothing held in its slab, a block hangs free.
    #[test]
    fn a_block_two_cells_past_its_support_is_amber_and_still_put() {
        let mut ed = field();
        let lh = ed.level_height;
        let pond = ed.map.terrain_index("pond");
        let i = ed.map.index(6, 6).unwrap();
        ed.map.terrain[i] = pond;
        // the drawn box's colour and the hook
        let ghost = |ed: &mut MapEditor, now: f64| {
            ed.ghost_tick(now);
            let (_, verts, _) = ed.extra_batches(ed.now).1.into_iter().find(|(k, _, _)| k == render::scene::GHOST).unwrap();
            crate::platform::clear_hooks();
            ed.blocks_hooks();
            ([verts[0].color[0], verts[0].color[1], verts[0].color[2]], crate::platform::hook("ghost").unwrap_or_default())
        };
        let hover = |ed: &mut MapEditor, (o, d): (Vec3, Vec3)| ed.blocks_input(o, d, true, false, false);
        // level with the wall's top block, from the east
        let east = (Vec3::new(11.5, 1.5 * lh, 5.5), Vec3::NEG_X);
        hover(&mut ed, east);
        assert_eq!(ed.blocks.hit.map(|h| h.at), Some((5, 5, 1)));
        assert_eq!(ghost(&mut ed, 0.0), (GHOST_BLUE, "walls|6,5,1||".to_string()), "one cell out: held by the wall");
        assert_eq!(ed.status, "");
        click(&mut ed, east);
        assert!(blocks(&ed).contains(&(6, 5, 1)));
        // two cells out, nothing under it: amber, said, and put
        hover(&mut ed, east);
        assert_eq!(ghost(&mut ed, 10.0), (GHOST_AMBER, "walls|7,5,1||7,5,1".to_string()));
        let g = ed.blocks_ghost().unwrap();
        assert_eq!((g.refused.len(), g.reason, g.amber.as_slice()), (0, None, &[((7, 5, 1), Some(2))][..]));
        assert_eq!(ed.status, "Blocks: this hangs 2 cells; a post or a deck under it?");
        let steps = ed.undo.len();
        click(&mut ed, east);
        assert!(blocks(&ed).contains(&(7, 5, 1)));
        assert_eq!(ed.undo.len(), steps + 1, "a hint, not a refusal");
        // as far out over the water south of the first: refused, and red wins
        assert_eq!(hang(&ed.map, (6, 6, 1), &[]), Some(2));
        let south = (Vec3::new(6.5, 1.5 * lh, 9.5), Vec3::NEG_Z);
        hover(&mut ed, south);
        assert_eq!(ghost(&mut ed, 20.0), (GHOST_RED, "walls|6,6,1|6,6,1|".to_string()));
        assert_eq!(ed.status, "Blocks: 6, 6 level 1 not added, no blocks on water");
        let (before, steps) = (blocks(&ed), ed.undo.len());
        click(&mut ed, south);
        assert_eq!((blocks(&ed), ed.undo.len()), (before, steps));
        // nothing in its slab holds it
        assert_eq!(hang(&ed.map, (0, 9, 2), &[]), None);
    }

    /// The Floors brush's ghost covers the cells a click lays, the tile on each; those off the
    /// map are red, as `can_floor` refuses them, and the click lays exactly the others in one
    /// undo step. The no-flooring brush shows the tiles that go, amber. Drawn as the tile itself,
    /// see-through at 0.5, its textured part keyed to cast no shadow.
    #[test]
    fn the_floor_ghost_lays_what_the_click_lays_and_refuses_what_it_refuses() {
        let mut ed = editor(game_content());
        let tile = "checker_floor";
        assert!(ed.content.props.get(tile).is_some(), "the game has its checker floor");
        ed.tool = Tool::Ground;
        (ed.floorer.on, ed.floorer.brush, ed.floorer.turn, ed.brush) = (true, tile.into(), 1, 1);
        // the corner: a 3 x 3 brush, five of its cells off the map
        ed.ground_hit = Some((0, 0));
        let g = ed.ghost_for(GhostKind::Floor).unwrap();
        assert_eq!(g.kind, GhostKind::Floor);
        assert_eq!(g.cells.len(), 9, "{g:?}");
        let off: Vec<_> = g.cells.iter().copied().filter(|&(x, z, _)| !ed.map.inside(x, z)).collect();
        assert_eq!(off.len(), 5);
        assert_eq!(g.refused, off.iter().map(|&c| (c, Refusal::Says("off the map"))).collect::<Vec<_>>());
        for &((x, z, _), why) in &g.refused {
            assert_eq!(ed.map.can_floor(x, z, &ed.content), Err(why.why()));
        }
        let laid: Vec<_> = g.pieces.iter().map(|(c, id, turn, flip)| ((c.0, c.1), id.as_str(), *turn, *flip)).collect();
        assert_eq!(laid, [((0, 0), tile, 1, false), ((1, 0), tile, 1, false), ((0, 1), tile, 1, false), ((1, 1), tile, 1, false)]);
        assert_eq!(g.reason, None, "the pointer's own cell is fine");
        crate::platform::clear_hooks();
        ed.ghost_tick(0.0);
        ed.blocks_hooks();
        assert_eq!(crate::platform::hook("ghost").as_deref(), Some("floor|0,0,0;-1,-1,0;0,-1,0;1,-1,0;-1,0,0;1,0,0;-1,1,0;0,1,0;1,1,0|-1,-1,0;0,-1,0;1,-1,0;-1,0,0;-1,1,0|"));
        // drawn: the tile at 0.5 under the ghost's keys, a red slab on each refused cell
        let fade = ed.extra_batches(ed.now).1;
        let ghost: Vec<_> = fade.iter().filter(|(k, _, _)| k.starts_with(render::scene::GHOST)).collect();
        assert!(!ghost.is_empty());
        assert!(ghost.iter().all(|(_, v, _)| v.iter().all(|v| v.color[3] == PIECE_ALPHA && v.toon == 1.0)));
        let reds = ghost.iter().flat_map(|(_, v, _)| v.iter()).filter(|v| v.color[0] > 2.0 * v.color[1] && v.color[0] > 2.0 * v.color[2]).count();
        let mut one = Mesh::default();
        world::buildings::aabb(&mut one, Vec3::ZERO, Vec3::ONE, [1.0; 4]);
        assert_eq!(reds, 5 * one.vertices.len(), "a slab on each refused cell (its faces shaded)");
        // the click: the four cells, as the ghost has them, one undo step
        let steps = ed.undo.len();
        ed.floor_input(true, true, true);
        ed.floor_stroke_ends();
        let mut put: Vec<_> = ed.map.floors.iter().map(|t| ((t.cell[0], t.cell[1]), t.tile.as_str(), t.turn, t.flip)).collect();
        put.sort();
        let mut want = laid.clone();
        want.sort();
        assert_eq!(put, want);
        assert_eq!(ed.undo.len(), steps + 1);
        // the no-flooring brush: the tiles about to go, amber; a cell without one isn't shown
        ed.floorer.brush = NONE.into();
        ed.ground_hit = Some((2, 1));
        let g = ed.ghost_for(GhostKind::Floor).unwrap();
        assert_eq!(g.taken, [(1, 0, 0), (1, 1, 0)]);
        assert_eq!((g.cells.as_slice(), g.refused.as_slice()), (&g.taken[..], &[][..]));
        ed.ghost_tick(1.0);
        let fade = ed.extra_batches(ed.now).1;
        assert!(fade.iter().filter(|(k, _, _)| k.starts_with(render::scene::GHOST)).flat_map(|(_, v, _)| v.iter()).all(|v| v.color[..3] == GHOST_AMBER));
        // the Floors brush off: no ghost
        ed.floorer.on = false;
        assert_eq!(ed.blocks_ghost(), None);
    }

    /// The blocks a node holds made `code` on the map (nothing else there).
    fn holding(ed: &mut MapEditor, node: world::volume::DualNode, code: u8) {
        ed.map.blocks.clear();
        for (_, &(x, z, s)) in node.blocks().iter().enumerate().filter(|&(bit, _)| code >> bit & 1 == 1) {
            ed.map.blocks.push(content::Block { at: [x, z], slab: s, style: String::new() });
        }
        ed.map.blocks.sort_by_key(content::Block::key);
        assert_eq!(world::volume::code(&ed.map, node), code);
    }

    /// Roof: the ghost goes round the click's own list (`roof_choices`). At a wall's foot on the
    /// ground, whose blocks a jetty's rim fills too, it never shows a jetty piece; at a set-back
    /// run it goes as the click does from the kerb laid there: the pent roof, the plain piece,
    /// the kerb again.
    #[test]
    fn roof_next_offers_what_the_click_lays() {
        let mut ed = editor(game_content());
        let kit = world::volume::kit(&ed.content).unwrap();
        // a wall two slabs high on the ground: its foot's node holds low 0000, high 0011
        for x in 3..=6 {
            for slab in 0..=1 {
                ed.map.blocks.push(content::Block { at: [x, 5], slab, style: String::new() });
            }
        }
        ed.map.blocks.sort_by_key(content::Block::key);
        let foot = world::volume::DualNode { at: [5, 5], slab: -1 };
        let code = world::volume::code(&ed.map, foot);
        assert!(kit.variants().iter().any(|v| v.occupancy == code && v.module.starts_with("jetty_under_")), "a rim fills the foot's blocks");
        // the plain piece alone, as before the rims came: the ghost red there, as the click has
        // no other piece to put
        let fits = roof_fits(&kit, &ed.content, &ed.map, foot);
        assert_eq!(fits.len(), 1, "{fits:?}");
        assert!(!fits[0].0.starts_with("jetty_"), "{fits:?}");
        ed.map.modules.clear();
        for _ in 0..=fits.len() {
            let next = roof_next(&kit, &ed.content, &ed.map, foot).unwrap();
            assert!(!next.0.starts_with("jetty_"), "{next:?}");
            ed.map.modules = vec![content::ModulePut { layer: content::ModuleLayer::Volume, at: foot.at, slab: foot.slab, module: next.0, turn: next.1, flip: next.2, by_hand: true }];
        }
        // a storey of 8 by 4 cells and over it one of 8 by 4 a cell further north, laid as
        // `roof_cycles_the_set_back_and_jetty_pieces` lays it: a set-back along the south front
        ed.map.blocks.clear();
        ed.map.modules.clear();
        for (z0, z1, s0, s1) in [(3, 6, 0, 1), (2, 5, 2, 3)] {
            for z in z0..=z1 {
                for x in 2..=9 {
                    for slab in s0..=s1 {
                        ed.map.blocks.push(content::Block { at: [x, z], slab, style: String::new() });
                    }
                }
            }
        }
        ed.map.blocks.sort_by_key(content::Block::key);
        ed.map.wfc.insert(world::volume::window::LAYER.into(), content::Wfc { seed: 0, v: content::WFC_VERSION });
        let every: Vec<(i32, i32, content::Level)> = ed.map.blocks.iter().map(|b| (b.at[0], b.at[1], b.slab)).collect();
        world::volume::window::relay(&mut ed.map, &world::volume::window::Rules::new(&kit, &ed.content), &every).unwrap().unwrap_or_else(|u| panic!("{}", u.report));
        let n = world::volume::DualNode { at: [5, 6], slab: 1 };
        let i = ed.map.modules.iter().position(|p| p.layer == content::ModuleLayer::Volume && p.at == n.at && p.slab == n.slab).unwrap();
        assert_eq!(ed.map.modules[i].module, "ledge_run");
        let mut seen = vec![];
        for _ in 0..3 {
            let (module, turn, flip) = roof_next(&kit, &ed.content, &ed.map, n).unwrap();
            seen.push(module.clone());
            let p = &mut ed.map.modules[i];
            (p.module, p.turn, p.flip) = (module, turn, flip);
        }
        assert_eq!(seen, ["skirt_run", "ground_run", "ledge_run"], "the click's order");
    }

    /// Roof: with the game's kit, `roof_next` goes through every piece that fits a node's blocks
    /// and back to the first, one after the piece laid there; the ghost at the node under the
    /// pointer is that next piece, red with why where no other piece fits.
    #[test]
    fn roof_next_cycles_every_piece_of_a_nodes_blocks() {
        let mut ed = editor(game_content());
        let kit = world::volume::kit(&ed.content).unwrap();
        // (a node holding the blocks alone: no recipe forces anything there, so a recipe's own
        // pieces aren't offered)
        let count = |code: u8| kit.variants().iter().enumerate().filter(|&(v, k)| k.occupancy == code && !kit.recipe_only(v as u32)).count();
        let many = (1..255u8).max_by_key(|&c| count(c)).unwrap();
        assert!(count(many) > 1, "some shape has more than one piece");
        let node = world::volume::DualNode { at: [5, 5], slab: 0 };
        holding(&mut ed, node, many);
        let fits = roof_fits(&kit, &ed.content, &ed.map, node);
        assert_eq!(fits.len(), count(many));
        let mut seen = vec![];
        ed.map.modules.clear();
        for _ in 0..=fits.len() {
            let next = roof_next(&kit, &ed.content, &ed.map, node).unwrap();
            seen.push(next.clone());
            ed.map.modules = vec![content::ModulePut { layer: content::ModuleLayer::Volume, at: node.at, slab: node.slab, module: next.0, turn: next.1, flip: next.2, by_hand: true }];
        }
        assert_eq!(&seen[..fits.len()], fits.as_slice(), "every piece once, in the kit's order");
        assert_eq!(seen[fits.len()], fits[0], "and back to the first");
        // the ghost: the pointer on a block's top near the node's corner
        let (bx, bz, bs) = node.blocks().into_iter().enumerate().filter(|&(bit, _)| many >> bit & 1 == 1).map(|(_, b)| b).max_by_key(|b| b.2).unwrap();
        let toward = |c: i32, n: i32| if c < n { n as f32 - 0.1 } else { n as f32 + 0.1 };
        ed.blocks.hit = Some(Hit { at: (bx, bz, bs), block: true, face: [0, 1, 0] });
        ed.last_ray = Some((Vec3::new(toward(bx, 5), 30.0, toward(bz, 5)), Vec3::NEG_Y));
        assert_eq!(ed.roof_target(), Some(world::volume::DualNode { at: [5, 5], slab: bs }));
        if bs == 0 {
            ed.map.modules.clear();
            let g = ed.ghost_for(GhostKind::Roof).unwrap();
            assert_eq!((g.kind, g.cells.as_slice(), g.refused.as_slice(), g.reason), (GhostKind::Roof, &[(5, 5, 0)][..], &[][..], None));
            assert_eq!(g.pieces, [((5, 5, 0), fits[0].0.clone(), fits[0].1, fits[0].2)]);
        }
        // a shape with one piece only: red, saying why
        if let Some(one) = (1..255u8).find(|&c| count(c) == 1 && c & 0xf != 0) {
            holding(&mut ed, node, one);
            let (bx, bz, _) = node.blocks().into_iter().enumerate().find(|&(bit, _)| one >> bit & 1 == 1 && bit < 4).map(|(_, b)| b).unwrap();
            ed.blocks.hit = Some(Hit { at: (bx, bz, 0), block: true, face: [0, 1, 0] });
            ed.last_ray = Some((Vec3::new(toward(bx, 5), 30.0, toward(bz, 5)), Vec3::NEG_Y));
            let g = ed.ghost_for(GhostKind::Roof).unwrap();
            assert_eq!((g.refused.as_slice(), g.reason), (&[((5, 5, 0), Refusal::Says(NO_OTHER_PIECE))][..], Some(NO_OTHER_PIECE)));
        }
        // off a block (the ground): no node, no ghost
        ed.blocks.hit = Some(Hit { at: (1, 1, 0), block: false, face: [0, 1, 0] });
        assert_eq!(ed.ghost_for(GhostKind::Roof), None);
    }

    /// Roof: the ghost is the next piece as one flat see-through shape in ghost blue (red where no
    /// other piece fits), not in its own colours, which over the piece laid there wouldn't show:
    /// all of it under the plain ghost key, uv cleared, at `ROOF_ALPHA`. So with the piece's
    /// model (its textured meshes too) as with the boxes drawn without one.
    #[test]
    fn the_roof_ghost_is_one_flat_ghost_blue_shape() {
        let mut ed = editor(game_content());
        let kit = world::volume::kit(&ed.content).unwrap();
        let count = |code: u8| kit.variants().iter().enumerate().filter(|&(v, k)| k.occupancy == code && !kit.recipe_only(v as u32)).count();
        let node = world::volume::DualNode { at: [5, 5], slab: 0 };
        let toward = |c: i32, n: i32| if c < n { n as f32 - 0.1 } else { n as f32 + 0.1 };
        // the pointer on a block's top of the low slab, near the node's corner
        let aim = |ed: &mut MapEditor, code: u8| {
            holding(ed, node, code);
            ed.map.modules.clear();
            let (bx, bz, _) = node.blocks().into_iter().enumerate().find(|&(bit, _)| code >> bit & 1 == 1 && bit < 4).map(|(_, b)| b).unwrap();
            ed.blocks.hit = Some(Hit { at: (bx, bz, 0), block: true, face: [0, 1, 0] });
            ed.last_ray = Some((Vec3::new(toward(bx, 5), 30.0, toward(bz, 5)), Vec3::NEG_Y));
        };
        let ghost = |ed: &MapEditor| {
            let fade = ed.extra_batches(ed.now).1;
            let ghost: Vec<_> = fade.into_iter().filter(|(k, _, _)| k.starts_with(render::scene::GHOST)).collect();
            assert!(!ghost.is_empty(), "a roof ghost is drawn");
            assert!(ghost.iter().all(|(k, _, _)| k == render::scene::GHOST), "{:?}", ghost.iter().map(|(k, _, _)| k).collect::<Vec<_>>());
            ghost.into_iter().flat_map(|(_, v, _)| v).collect::<Vec<_>>()
        };
        let flat = |verts: &[render::map::MapVertex], rgb: [f32; 3]| verts.iter().all(|v| v.color[..3] == rgb && v.uv == [0.0; 2] && v.color[3] == ROOF_ALPHA && v.toon == 1.0);
        ed.tool = Tool::Build;
        ed.blocks.place = BuildPlace::Roof;
        let many = (1..255u8).filter(|c| c & 0xf != 0).max_by_key(|&c| count(c)).unwrap();
        assert!(count(many) > 1, "some shape has more than one piece");
        aim(&mut ed, many);
        let g = ed.ghost_for(GhostKind::Roof).unwrap();
        assert!(g.refused.is_empty(), "{g:?}");
        let piece = g.pieces[0].1.clone();
        // the test content has no model for it: the boxes, blue
        ed.ghost_tick(0.0);
        let verts = ghost(&ed);
        assert!(flat(&verts, GHOST_BLUE), "{:?}", verts[0]);
        // with its model: a plain part in its own colour and a textured part, both blue and flat
        let mut model = world::gltf_in::Model::default();
        world::buildings::aabb(&mut model.scene.plain, Vec3::ZERO, Vec3::ONE, [0.9, 0.6, 0.5, 1.0]);
        let mut skin = Mesh::default();
        world::buildings::aabb(&mut skin, Vec3::splat(0.1), Vec3::splat(0.9), [1.0; 4]);
        for v in &mut skin.vertices {
            v.uv = [0.25, 0.75];
        }
        model.scene.textured.insert("plaster".into(), skin);
        let n = model.scene.plain.vertices.len() + model.scene.textured["plaster"].vertices.len();
        ed.models.insert(world::laid::model_key(&piece), model);
        ed.ghost_tick(1.0);
        let verts = ghost(&ed);
        assert_eq!(verts.len(), n, "the model's own parts, not the boxes");
        assert!(flat(&verts, GHOST_BLUE), "{:?}", verts[0]);
        // a shape with one piece only: red, the same flat shape
        let one = (1..255u8).find(|&c| count(c) == 1 && c & 0xf != 0).unwrap();
        aim(&mut ed, one);
        ed.ghost_tick(2.0);
        let g = ed.blocks.drawn.ghost.clone().unwrap();
        assert_eq!(g.reason, Some(NO_OTHER_PIECE));
        assert!(flat(&ghost(&ed), GHOST_RED));
    }
}
