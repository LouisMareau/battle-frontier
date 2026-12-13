//! The volume layer's solve, as the solver takes it: the dual nodes round a map's blocks, each
//! with the eight blocks it holds (its occupancy code, as `content::socket` has it), the graph
//! joining them through their six faces, and each node's starting domain, the kit's variants that
//! fill exactly its blocks. Shapes and tags mate in the kit's table (`kit::Kit`); here only which
//! variants a node may take, from the blocks. Nothing here solves or reads terrain: terrain stays
//! procedural (decision D1), and past the map's edge is empty.
//!
//! A node `[x, z]` is the corner shared by cells `x - 1` and `x` along x, `z - 1` and `z` along
//! z, as a laid module's `at` (`ModulePut`); its `slab` is the low one of its two. In half cells
//! from the map's north-west corner it is at `(2x, 2z)`, its middle at level `slab + 1`. Bit
//! `slab * 4 + place` of its code is the block there, places nw, ne, sw, se (`socket::NW`...).

use content::socket::Dir;
use content::{Content, Level};

use crate::kit::Kit;
use crate::wfc::{bits, BuildError, Graph, Node, Problem};
use crate::WorldMap;

pub mod window;

/// A dual node of the volume layer: the corner `at` of four cells, slabs `slab` and `slab + 1`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct DualNode {
    pub at: [i32; 2],
    pub slab: Level,
}

impl DualNode {
    /// The order nodes are kept in, as laid modules are: row by row, then up.
    pub fn key(&self) -> (i32, i32, Level) {
        (self.at[1], self.at[0], self.slab)
    }

    /// The eight blocks it holds, by bit: (cell x, cell z, slab).
    pub fn blocks(&self) -> [(i32, i32, Level); 8] {
        let [x, z] = self.at;
        let cells = [(x - 1, z - 1), (x, z - 1), (x - 1, z), (x, z)];
        std::array::from_fn(|bit| {
            let (cx, cz) = cells[bit % 4];
            (cx, cz, self.slab.saturating_add((bit / 4) as Level))
        })
    }

    /// The node beyond its face `dir` (none past the levels a slab can be).
    pub fn beyond(&self, dir: Dir) -> Option<DualNode> {
        let [x, z] = self.at;
        let (at, slab) = match dir {
            Dir::North => ([x, z - 1], Some(self.slab)),
            Dir::East => ([x + 1, z], Some(self.slab)),
            Dir::South => ([x, z + 1], Some(self.slab)),
            Dir::West => ([x - 1, z], Some(self.slab)),
            Dir::Up => ([x, z], self.slab.checked_add(1)),
            Dir::Down => ([x, z], self.slab.checked_sub(1)),
        };
        slab.map(|slab| DualNode { at, slab })
    }
}

impl PartialOrd for DualNode {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for DualNode {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.key().cmp(&other.key())
    }
}

/// Is there a block in slab `s` of a cell? None past the map's edge (empty, as the Abyss).
fn filled(map: &WorldMap, x: i32, z: i32, s: Level) -> bool {
    map.inside(x, z) && map.block_at(x, z, s).is_some()
}

/// A node's occupancy code: the map's blocks among its eight (0 to 255).
pub fn code(map: &WorldMap, node: DualNode) -> u8 {
    node.blocks()
        .iter()
        .enumerate()
        .filter(|&(_, &(x, z, s))| filled(map, x, z, s))
        .fold(0, |code, (bit, _)| code | 1 << bit)
}

/// Every node holding a block of the map (each block is in eight), sorted by `DualNode::key`:
/// the nodes a whole-map solve lays. The others hold nothing (all air).
pub fn nodes_of(map: &WorldMap) -> Vec<DualNode> {
    let mut out = Vec::with_capacity(map.blocks.len() * 8);
    for b in map.blocks.iter().filter(|b| map.inside(b.at[0], b.at[1])) {
        for (dx, dz) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
            for slab in [b.slab.checked_sub(1), Some(b.slab)].into_iter().flatten() {
                out.push(DualNode { at: [b.at[0] + dx, b.at[1] + dz], slab });
            }
        }
    }
    out.sort();
    out.dedup();
    out
}

/// A set of dual nodes ready to solve: their codes, and the graph joining each to the
/// neighbours in the set through its six faces (directions as `socket::Dir`, the volume kit's
/// faces). A neighbour left out isn't joined: it is free, or the caller pins what stands there.
#[derive(Clone, Debug)]
pub struct Dual {
    /// the nodes, sorted (`DualNode::key`): the solver's node `i` is the `i`th
    pub nodes: Vec<DualNode>,
    /// each node's occupancy code
    pub codes: Vec<u8>,
    pub graph: Graph,
}

impl Dual {
    /// The nodes given (in any order; one of each is kept) over the map's blocks.
    pub fn new(map: &WorldMap, nodes: impl IntoIterator<Item = DualNode>) -> Result<Dual, BuildError> {
        let mut nodes: Vec<DualNode> = nodes.into_iter().collect();
        nodes.sort();
        nodes.dedup();
        let codes = nodes.iter().map(|&n| code(map, n)).collect();
        let mut graph = Graph::builder(nodes.len() as u32, Dir::ALL.len() as u8);
        for (i, n) in nodes.iter().enumerate() {
            for d in Dir::ALL {
                if let Some(j) = n.beyond(d).and_then(|b| nodes.binary_search(&b).ok()) {
                    graph.edge(i as Node, j as Node, d.index() as u8);
                }
            }
        }
        Ok(Dual { nodes, codes, graph: graph.build()? })
    }

    /// Every node of the map's blocks (`nodes_of`).
    pub fn of(map: &WorldMap) -> Result<Dual, BuildError> {
        Dual::new(map, nodes_of(map))
    }

    /// The pieces of the graph (nodes joined through their faces), each sorted, in the order of
    /// their first node: a map's buildings, for the kit's `building` scope. Blocks a cell or
    /// more apart are two pieces; blocks touching only at an edge or a corner are one.
    pub fn components(&self) -> Vec<Vec<Node>> {
        let n = self.nodes.len();
        let mut piece = vec![usize::MAX; n];
        let mut out: Vec<Vec<Node>> = vec![];
        for start in 0..n {
            if piece[start] != usize::MAX {
                continue;
            }
            let p = out.len();
            piece[start] = p;
            let mut stack = vec![start as Node];
            let mut nodes = vec![];
            while let Some(a) = stack.pop() {
                nodes.push(a);
                for e in self.graph.out(a) {
                    if piece[e.to as usize] == usize::MAX {
                        piece[e.to as usize] = p;
                        stack.push(e.to);
                    }
                }
            }
            nodes.sort_unstable();
            out.push(nodes);
        }
        out
    }

    /// The solver's node for a dual node, if it's in the set.
    pub fn index(&self, node: DualNode) -> Option<Node> {
        self.nodes.binary_search(&node).ok().map(|i| i as Node)
    }

    /// The problem over these nodes: the kit's table and weights, each node kept to its
    /// starting domain (`domain`). A node whose code no variant fills has an empty domain, so
    /// the solve fails at its root (`ConflictKind::Initial`) and `lacking` says which.
    pub fn problem(&self, kit: &Kit) -> Result<Problem, BuildError> {
        let mut p = kit.problem(self.graph.clone())?;
        let mut masks: Vec<(u8, Vec<u64>)> = vec![];
        for (i, &c) in self.codes.iter().enumerate() {
            let at = match masks.iter().position(|(k, _)| *k == c) {
                Some(at) => at,
                None => {
                    masks.push((c, domain(kit, c)));
                    masks.len() - 1
                }
            };
            p.pin_mask(i as Node, &masks[at].1)?;
        }
        Ok(p)
    }

    /// The nodes whose blocks no variant of the kit fills, in order: what a kit lacks here.
    pub fn lacking(&self, kit: &Kit) -> Vec<(DualNode, u8)> {
        self.nodes
            .iter()
            .zip(&self.codes)
            .filter(|&(_, &c)| !kit.variants().iter().any(|v| v.occupancy == c))
            .map(|(&n, &c)| (n, c))
            .collect()
    }
}

/// A node's starting domain: the kit's variants whose blocks are exactly `code`, as the
/// solver's words (`bits`), but those a recipe keeps for where it forces their tag
/// (`Kit::recipe_only`), unless only they fill `code`.
pub fn domain(kit: &Kit, code: u8) -> Vec<u64> {
    let fill: Vec<u32> = (0..kit.variants().len() as u32).filter(|&v| kit.variants()[v as usize].occupancy == code).collect();
    let free: Vec<u32> = fill.iter().copied().filter(|&v| !kit.recipe_only(v)).collect();
    bits::mask(kit.variants().len() as u32, if free.is_empty() { &fill } else { &free })
}

/// The kit of the game's volume modules (`Kit::of`), for a map's whole solve.
pub fn kit(content: &Content) -> Result<Kit, BuildError> {
    Kit::of(content, content::ModuleLayer::Volume)
}

/// What the volume layer lays over all of a map's blocks: every node (`nodes_of`) solved at
/// once with the kit, from the `wfc` header's seed, as laid records in order; or the solver's
/// conflict. No window and no ring: a whole bake, as a test map is made.
pub fn solve_whole(map: &WorldMap, kit: &Kit, seed: u32) -> Result<Result<Vec<content::ModulePut>, crate::wfc::Conflict>, BuildError> {
    let dual = Dual::of(map)?;
    let solved = crate::wfc::solve(dual.problem(kit)?, u64::from(seed), crate::wfc::Budgets::default())?;
    Ok(solved.map(|s| {
        dual.nodes
            .iter()
            .zip(&s.variants)
            .map(|(n, &v)| {
                let (module, turn, flip) = kit.key(v).expect("a variant of the kit");
                content::ModulePut { layer: content::ModuleLayer::Volume, at: n.at, slab: n.slab, module: module.into(), turn, flip, by_hand: false }
            })
            .collect()
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wfc::local::Global;
    use crate::wfc::{bits, Dice};
    use content::socket::{class_key, occupancy_strings, Shape};
    use content::{Module, ModuleLayer, Occupancy};

    pub(super) fn block(x: i32, z: i32, slab: Level) -> content::Block {
        content::Block { at: [x, z], slab, style: String::new() }
    }

    /// A map of `w` by `d` cells with random blocks in slabs 0 to 3, a third of them filled.
    pub(super) fn random_map(dice: &mut Dice, w: usize, d: usize) -> WorldMap {
        let mut m = WorldMap::new("t", "Test", w, d, "grass");
        m.level.fill(0);
        for z in 0..d as i32 {
            for x in 0..w as i32 {
                for s in 0..4 {
                    if dice.below(3) == 0 {
                        m.blocks.push(block(x, z, s));
                    }
                }
            }
        }
        m.blocks.sort_by_key(content::Block::key);
        m
    }

    pub(super) fn module(id: &str, code: u8, mirror: bool, plain: bool, tags: &[(&str, String)]) -> Module {
        let (low, high) = occupancy_strings(code);
        Module {
            id: id.into(),
            layer: ModuleLayer::Volume,
            mesh: format!("models/{id}.glb"),
            weight: 1,
            mirror,
            plain,
            occupancy: Some(Occupancy { low, high }),
            tags: content::Faces(tags.iter().map(|(f, t)| (f.to_string(), t.clone())).collect()),
            ..Default::default()
        }
    }

    /// One plain, untagged module for every class of blocks up to a turn and the mirror.
    pub(super) fn plain_kit() -> Vec<Module> {
        (0..=255u8).filter(|&c| class_key(c, true) == c).map(|c| module(&format!("plain_{c:03}"), c, true, true, &[])).collect()
    }

    /// `n` random modules of random blocks, tagged on random faces with random tags (chiral or
    /// not, pointed on up and down or not), mirrored or not.
    pub(super) fn tagged(dice: &mut Dice, n: usize) -> Vec<Module> {
        (0..n)
            .map(|i| {
                let mut tags = vec![];
                for d in Dir::ALL {
                    if dice.below(2) == 0 {
                        continue;
                    }
                    let mut t = ["stone", "wood", "glass"][dice.below(3) as usize].to_string();
                    t.push_str(["", "+", "-"][dice.below(3) as usize]);
                    if !d.is_side() && dice.below(2) == 0 {
                        t.push_str(&format!("@{}", dice.below(4)));
                    }
                    tags.push((d.name(), t));
                }
                module(&format!("tagged_{i:02}"), dice.below(256) as u8, dice.below(2) == 0, false, &tags)
            })
            .collect()
    }

    #[test]
    fn the_classes_of_eight_blocks_are_55_and_70() {
        let count = |mirror: bool| {
            let mut keys: Vec<u8> = (0..=255u8).map(|c| class_key(c, mirror)).collect();
            keys.sort_unstable();
            keys.dedup();
            keys.len()
        };
        assert_eq!((count(true), count(false)), (55, 70));
        assert_eq!((count(true), count(false)), (content::MIRROR_CLASSES, content::TURN_CLASSES));
        // the plain kit covers them all: every code has a plain variant, one module a class
        let k = Kit::new(&plain_kit(), ModuleLayer::Volume).unwrap();
        assert_eq!(plain_kit().len(), 55);
        for c in 0..=255u8 {
            assert!(bits::count(&domain(&k, c)) >= 1, "code {c}");
        }
    }

    #[test]
    fn a_nodes_code_is_its_eight_blocks_and_the_map_edge_is_empty() {
        let mut m = WorldMap::new("t", "Test", 3, 2, "grass");
        m.level.fill(0);
        m.blocks = vec![block(0, 0, 0), block(1, 0, 0), block(1, 0, 1), block(0, 1, 2)];
        // node [1, 1] slab 0: nw (0, 0) and ne (1, 0) low, ne high
        assert_eq!(code(&m, DualNode { at: [1, 1], slab: 0 }), 0b0010_0011);
        // the corner node [0, 0]: only se (0, 0) is on the map
        assert_eq!(code(&m, DualNode { at: [0, 0], slab: 0 }), 0b0000_1000);
        assert_eq!(code(&m, DualNode { at: [0, 0], slab: -1 }), 0b1000_0000);
        // a block past the edge is no block
        m.blocks.push(block(3, 0, 0));
        m.blocks.sort_by_key(content::Block::key);
        assert_eq!(code(&m, DualNode { at: [3, 1], slab: 0 }), 0);
        let nodes = nodes_of(&m);
        assert!(nodes.is_sorted() && nodes.windows(2).all(|p| p[0] != p[1]));
        assert!(nodes.iter().all(|&n| code(&m, n) != 0), "only nodes holding a block");
        // each block on the map is in eight nodes, the same nodes the blocks name
        assert_eq!(nodes.len(), 8 + 4 + 4 + 7, "{nodes:?}");
        let mut via_blocks: Vec<DualNode> = vec![];
        for b in m.blocks.iter().filter(|b| m.inside(b.at[0], b.at[1])) {
            for n in &nodes {
                if n.blocks().contains(&(b.at[0], b.at[1], b.slab)) {
                    via_blocks.push(*n);
                }
            }
        }
        via_blocks.sort();
        via_blocks.dedup();
        assert_eq!(via_blocks, nodes);
    }

    /// Two neighbouring nodes share four blocks, so their faces' shapes mate by construction.
    #[test]
    fn neighbouring_nodes_shapes_mate_for_random_blocks() {
        let mut dice = Dice::new(11);
        for _ in 0..20 {
            let m = random_map(&mut dice, 5, 4);
            let dual = Dual::of(&m).unwrap();
            assert_eq!(dual.nodes, nodes_of(&m));
            let mut edges = 0;
            for (i, n) in dual.nodes.iter().enumerate() {
                for e in dual.graph.out(i as Node) {
                    let d = Dir::ALL[e.dir as usize];
                    assert_eq!(Some(dual.nodes[e.to as usize]), n.beyond(d));
                    let (a, b) = (dual.codes[i], dual.codes[e.to as usize]);
                    assert!(Shape::of(a, d).mates(Shape::of(b, d.opposite())), "{n:?} {d:?}: {a:08b} {b:08b}");
                    edges += 1;
                }
                // a neighbour left out holds nothing, and the face toward it is empty
                for d in Dir::ALL {
                    if let Some(b) = n.beyond(d).filter(|b| dual.index(*b).is_none()) {
                        assert_eq!(code(&m, b), 0);
                        assert!(Shape::of(dual.codes[i], d).mates(Shape::of(0, d.opposite())));
                    }
                }
            }
            // every edge has its way back
            assert_eq!(edges, dual.graph.edge_count());
            for (i, _) in dual.nodes.iter().enumerate() {
                for e in dual.graph.out(i as Node) {
                    let back = Dir::ALL[e.dir as usize].opposite().index() as u8;
                    assert!(dual.graph.out(e.to).iter().any(|f| f.to == i as Node && f.dir == back));
                }
            }
        }
    }

    /// The node set given is the graph: a window's nodes are joined among themselves only.
    #[test]
    fn a_given_set_is_joined_within_itself() {
        let mut m = WorldMap::new("t", "Test", 4, 4, "grass");
        m.blocks = vec![block(1, 1, 0), block(2, 1, 0)];
        let all = nodes_of(&m);
        let some: Vec<DualNode> = all.iter().copied().filter(|n| n.at[0] <= 2).rev().collect();
        let dual = Dual::new(&m, some.clone()).unwrap();
        assert!(dual.nodes.is_sorted() && dual.nodes.len() == some.len());
        for (i, _) in dual.nodes.iter().enumerate() {
            assert!(dual.graph.out(i as Node).iter().all(|e| dual.nodes[e.to as usize].at[0] <= 2));
        }
        assert_eq!(dual.index(DualNode { at: [3, 1], slab: 0 }), None);
        assert!(dual.index(DualNode { at: [2, 1], slab: 0 }).is_some());
    }

    /// A node's domain is the variants filling exactly its blocks; with tagged variants pinned
    /// round it at random, the plain variant of its code still mates every one of them (a face
    /// with no tag meets anything on the volume layer).
    #[test]
    fn the_plain_variant_mates_any_pinned_neighbour() {
        let mut dice = Dice::new(5);
        for round in 0..12 {
            let mut modules = plain_kit();
            modules.extend(tagged(&mut dice, 30));
            let k = Kit::new(&modules, ModuleLayer::Volume).unwrap();
            let m = random_map(&mut dice, 4, 4);
            let dual = Dual::of(&m).unwrap();
            assert!(dual.lacking(&k).is_empty());
            let doms: Vec<Vec<u32>> = dual.codes.iter().map(|&c| bits::ones(&domain(&k, c)).collect()).collect();
            for (i, d) in doms.iter().enumerate() {
                assert!(d.iter().all(|&v| k.variants()[v as usize].occupancy == dual.codes[i]));
                let n = k.variants().iter().filter(|v| v.occupancy == dual.codes[i]).count();
                assert_eq!(d.len(), n);
            }
            // a random variant pinned at every node, from its domain: the ring of any node
            let pinned: Vec<u32> = doms.iter().map(|d| d[dice.below(d.len() as u64) as usize]).collect();
            for (i, _) in dual.nodes.iter().enumerate() {
                let plain = doms[i].iter().copied().find(|&v| k.variants()[v as usize].module.starts_with("plain_")).expect("a plain variant");
                for e in dual.graph.out(i as Node) {
                    let other = pinned[e.to as usize];
                    assert!(bits::contains(k.compat().allowed(e.dir, plain), other), "round {round}: {:?} {} {:?}", k.key(plain), e.dir, k.key(other));
                    let back = Dir::ALL[e.dir as usize].opposite().index() as u8;
                    assert!(bits::contains(k.compat().allowed(back, other), plain));
                }
            }
        }
    }

    pub(super) fn root() -> std::path::PathBuf {
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
    }

    /// The starter house kit's test map: a two-storey house of 5 by 4 cells with a raised
    /// middle, two wings making inner corners, and a step along its south side; terrain flat.
    pub(super) fn house_blocks() -> WorldMap {
        let mut m = WorldMap::new("block_house", "Block house", 12, 10, "grass");
        let mut put = |xs: std::ops::RangeInclusive<i32>, zs: std::ops::RangeInclusive<i32>, slabs: std::ops::RangeInclusive<Level>| {
            for z in zs.clone() {
                for x in xs.clone() {
                    for s in slabs.clone() {
                        m.blocks.push(block(x, z, s));
                    }
                }
            }
        };
        put(2..=6, 2..=5, 0..=1); // the house
        put(3..=5, 3..=4, 2..=2); // its raised middle
        put(7..=8, 4..=5, 0..=1); // the wing
        put(3..=4, 0..=1, 0..=1); // the back wing
        put(3..=5, 6..=6, 0..=0); // the step
        m.blocks.sort_by_key(content::Block::key);
        m.blocks.dedup_by_key(|b| b.key());
        m
    }

    /// The house pieces a test house shows: one of each group at least.
    const HOUSE_PIECES: [&[&str]; 7] = [&["house_wall", "house_window"], &["house_corner"], &["house_inner_corner"], &["roof_slope"], &["roof_end"], &["roof_ridge"], &["stairs"]];

    fn shows_every_piece(modules: &[content::ModulePut]) -> bool {
        HOUSE_PIECES.iter().all(|ids| modules.iter().any(|p| ids.contains(&p.module.as_str())))
    }

    /// Writes `content/data/maps/block_house.json`: the house's blocks and their whole bake, from
    /// the first seed whose bake shows every house piece (the solver picks plain or decorated by
    /// weight, so a seed may leave one out). Run by hand after the kit changes:
    /// `cargo test -p engine-world --lib volume::tests::write_the_house -- --ignored`.
    #[test]
    #[ignore]
    fn write_the_house() {
        let content = content::disk::load(&root());
        let k = kit(&content).unwrap();
        let mut m = house_blocks();
        let (seed, modules) = (1..=200)
            .map(|seed| (seed, solve_whole(&m, &k, seed).unwrap().expect("the starter kit always solves")))
            .find(|(_, laid)| shows_every_piece(laid))
            .expect("a seed showing every piece");
        m.modules = modules;
        m.wfc.insert("volume".into(), content::Wfc { seed, v: content::WFC_VERSION });
        std::fs::write(root().join("content/data/maps/block_house.json"), content::to_text(&m.to_record())).unwrap();
    }

    /// The starter kit: every way eight blocks can be filled has a plain module, nothing is said
    /// against it, it holds no global constraint, and so every node of any blocks has a domain.
    #[test]
    fn the_starter_kit_covers_every_class() {
        let content = content::disk::load(&root());
        let volume: Vec<&Module> = content.modules.iter().filter(|m| m.layer == ModuleLayer::Volume).collect();
        assert_eq!(content::kit_problems(volume.iter().copied(), ModuleLayer::Volume), Vec::<String>::new());
        assert_eq!(
            content::kit_coverage(volume.iter().copied(), ModuleLayer::Volume).unwrap(),
            "modules: volume: plain modules cover 55 of 70 turn classes (15 lack one), 55 of 55 with mirrors (0 lack one)"
        );
        let k = kit(&content).unwrap();
        for c in 0..=255u8 {
            assert!(bits::count(&domain(&k, c)) >= 1, "code {c:08b}");
        }
        let mut dice = Dice::new(17);
        for _ in 0..5 {
            let m = random_map(&mut dice, 6, 5);
            assert!(Dual::of(&m).unwrap().lacking(&k).is_empty());
            assert!(solve_whole(&m, &k, 3).unwrap().is_ok(), "global constraints off: any blocks solve");
        }
    }

    /// The test house as committed: its blocks, and the bake a whole solve of them lays from the
    /// header's seed, each module filling its node's blocks, neighbours mating, and walls,
    /// corners, roof and stairs among them.
    #[test]
    fn a_house_of_blocks_gets_walls_corners_roof_and_stairs() {
        let content = content::disk::load(&root());
        let rec = content.maps.get("block_house").expect("the house's test map");
        let m = WorldMap::from_record(rec);
        assert_eq!(m.blocks, house_blocks().blocks);
        let k = kit(&content).unwrap();
        let seed = m.wfc.get("volume").map(|w| w.seed).unwrap();
        let fresh = solve_whole(&m, &k, seed).unwrap().unwrap();
        assert_eq!(m.modules, fresh, "the bake is the whole solve's (write_the_house makes it)");
        let dual = Dual::of(&m).unwrap();
        assert_eq!(m.modules.iter().map(|p| DualNode { at: p.at, slab: p.slab }).collect::<Vec<_>>(), dual.nodes);
        let laid: Vec<&content::ModuleVariant> = m.modules.iter().map(|p| &k.variants()[k.index_of(&p.module, p.turn, p.flip).unwrap() as usize]).collect();
        for (i, v) in laid.iter().enumerate() {
            assert_eq!(v.occupancy, dual.codes[i], "{:?}", dual.nodes[i]);
            for e in dual.graph.out(i as Node) {
                assert!(v.mates(e.dir as usize, laid[e.to as usize]), "{:?} {} {:?}", v.key(), e.dir, laid[e.to as usize].key());
            }
        }
        assert!(shows_every_piece(&m.modules), "walls, corners, roof and stairs laid");
        let problems: Vec<String> = content.validate().into_iter().filter(|p| p.starts_with("maps/block_house") || p.starts_with("modules")).collect();
        assert!(problems.is_empty(), "{problems:?}");
    }

    /// The problem keeps each node to its domain; a kit lacking a code says where, and the
    /// solve fails at its root rather than lay something else.
    #[test]
    fn the_problem_keeps_nodes_to_their_blocks() {
        use crate::wfc::{solve, Budgets, ConflictKind};
        let mut m = WorldMap::new("t", "Test", 4, 3, "grass");
        m.blocks = vec![block(1, 1, 0), block(2, 1, 0), block(2, 1, 1)];
        m.blocks.sort_by_key(content::Block::key);
        let dual = Dual::of(&m).unwrap();
        let k = Kit::new(&plain_kit(), ModuleLayer::Volume).unwrap();
        let s = solve(dual.problem(&k).unwrap(), 3, Budgets::default()).unwrap().expect("plain modules always solve");
        for (i, &v) in s.variants.iter().enumerate() {
            assert_eq!(k.variants()[v as usize].occupancy, dual.codes[i]);
        }
        // without the class of a lone block's corner (and its turns and mirror)
        let corner = class_key(0b0000_0001, true);
        let short: Vec<Module> = plain_kit().into_iter().filter(|m| m.id != format!("plain_{corner:03}")).collect();
        let k = Kit::new(&short, ModuleLayer::Volume).unwrap();
        let lacking = dual.lacking(&k);
        assert!(!lacking.is_empty() && lacking.iter().all(|&(_, c)| class_key(c, true) == corner));
        let c = solve(dual.problem(&k).unwrap(), 3, Budgets::default()).unwrap().unwrap_err();
        assert_eq!(c.kind, ConflictKind::Initial);
    }

    /// Two walls of `len` blocks, two high, along rows 1 and 4: two buildings (no node holds a
    /// block of both).
    fn two_walls(len: i32) -> WorldMap {
        let mut m = WorldMap::new("walls", "Walls", len as usize + 3, 7, "grass");
        m.level.fill(0);
        for x in 1..=len {
            for s in 0..2 {
                m.blocks.push(block(x, 1, s));
                m.blocks.push(block(x, 4, s));
            }
        }
        m.blocks.sort_by_key(content::Block::key);
        m
    }

    fn counted(m: Module, min: Option<u32>, max: Option<u32>, scope: &str) -> Module {
        Module { count: Some(content::DetailCount { min, max, scope: scope.into() }), ..m }
    }

    #[test]
    fn a_maps_buildings_are_the_pieces_of_its_nodes() {
        let dual = Dual::of(&two_walls(5)).unwrap();
        let pieces = dual.components();
        assert_eq!(pieces.len(), 2);
        let mut all: Vec<Node> = pieces.concat();
        all.sort_unstable();
        assert_eq!(all, (0..dual.nodes.len() as Node).collect::<Vec<_>>(), "every node once");
        for p in &pieces {
            let row = |x: Node| dual.nodes[x as usize].at[1] < 3;
            assert!(p.is_sorted() && p.iter().all(|&x| row(x) == row(p[0])), "one wall each");
        }
    }

    /// The starter kit's records declare nothing: its windows solve as they always have.
    #[test]
    fn the_starter_kit_declares_no_global() {
        let content = content::disk::load(&root());
        let k = kit(&content).unwrap();
        let m = WorldMap::from_record(content.maps.get("block_house").expect("the house's test map"));
        assert!(k.declared_globals(&Dual::of(&m).unwrap()).is_empty());
        assert!(k.variants().iter().all(|v| v.walk == 0));
    }

    /// A module's `count` is a `Count` per scope: the whole map, or each building, over the
    /// module's variants; a missing bound is 0 or the scope's size.
    #[test]
    fn a_counted_module_is_a_count_over_each_scope() {
        let dual = Dual::of(&two_walls(5)).unwrap();
        let brick = || module("brick", 0b0011_0011, true, false, &[("west", "brick".into()), ("east", "brick".into())]);
        let mut modules = plain_kit();
        modules.push(counted(brick(), Some(2), None, "building"));
        let k = Kit::new(&modules, ModuleLayer::Volume).unwrap();
        let set: Vec<u32> = (0..k.variants().len() as u32).filter(|&v| k.variants()[v as usize].module == "brick").collect();
        assert!(!set.is_empty());
        let want: Vec<Global> = dual
            .components()
            .into_iter()
            .map(|nodes| Global::Count { max: nodes.len() as u32, nodes, set: set.clone(), min: 2, offset: 0 })
            .collect();
        assert_eq!(k.declared_globals(&dual), want);
        modules.pop();
        modules.push(counted(brick(), None, Some(3), "map"));
        let k = Kit::new(&modules, ModuleLayer::Volume).unwrap();
        let all: Vec<Node> = (0..dual.nodes.len() as Node).collect();
        assert_eq!(k.declared_globals(&dual), [Global::Count { nodes: all, set, min: 0, max: 3, offset: 0 }]);
        // the other layers' kits declare none here (the detail layer's rules lay its counts)
        let rail = Module { id: "rail".into(), layer: ModuleLayer::Stroke, style: "fence".into(), mesh: "m.glb".into(), ..Default::default() };
        assert!(Kit::new(&[rail], ModuleLayer::Stroke).unwrap().declared_globals(&dual).is_empty());
    }

    /// Modules with `walk` are the walkable members of a `Connected` per building, each variant
    /// open on the faces its way of `walk` names.
    #[test]
    fn walk_modules_are_connected_per_building() {
        let dual = Dual::of(&two_walls(5)).unwrap();
        let mut modules = plain_kit();
        modules.push(Module { walk: vec!["east".into(), "west".into()], ..module("walkway", 0b0011_0011, true, false, &[]) });
        let k = Kit::new(&modules, ModuleLayer::Volume).unwrap();
        let member: Vec<u32> = (0..k.variants().len() as u32).filter(|&v| k.variants()[v as usize].module == "walkway").collect();
        let globals = k.declared_globals(&dual);
        assert_eq!(globals.len(), 2, "one per wall");
        for (g, piece) in globals.iter().zip(dual.components()) {
            let Global::Connected { scope, member: m, sockets, anchors } = g else { panic!("{g:?}") };
            assert_eq!((scope, m, anchors.len()), (&piece, &member, 0));
            for &v in &member {
                let walk = k.variants()[v as usize].walk;
                assert_ne!(walk, 0);
                for d in Dir::ALL {
                    assert_eq!(sockets.opens(v, d.index() as u8), walk >> d.index() & 1 == 1, "{:?} {d:?}", k.variants()[v as usize].key());
                    assert_eq!(sockets.opposite(d.index() as u8), Some(d.opposite().index() as u8));
                }
            }
        }
    }

    /// A count the records declare reaches the window's solve as one the rules add in code
    /// does: the same window grows, the same pieces are laid; and asked for more than the map
    /// holds, nothing is laid (D2).
    #[test]
    fn a_declared_count_lays_as_the_same_count_in_code() {
        use window::{relay, touched, Area, Rules, GROWTH};
        let mut m = two_walls(25);
        let change = (13, 1, 2);
        m.blocks.push(block(change.0, change.1, change.2));
        m.blocks.sort_by_key(content::Block::key);
        let brick = module("brick", 0b0011_0011, true, false, &[("west", "brick".into()), ("east", "brick".into())]);
        let mut modules = plain_kit();
        modules.push(brick.clone());
        let plain = Kit::new(&modules, ModuleLayer::Volume).unwrap();
        // baked with no brick: the window must hold every one the count asks for
        m.modules = solve_whole(&m, &Kit::new(&plain_kit(), ModuleLayer::Volume).unwrap(), 1).unwrap().unwrap();
        let brick_codes: Vec<u8> = plain.variants().iter().filter(|v| v.module == "brick").map(|v| v.occupancy).collect();
        let dual = Dual::of(&m).unwrap();
        let area = Area::round(&touched(&[change]), 2);
        let room = dual.nodes.iter().zip(&dual.codes).filter(|&(n, &c)| area.contains(*n) && brick_codes.contains(&c)).count() as u32;
        let none = |_: &Dual| vec![];
        for min in [room + 1, dual.nodes.len() as u32 + 1] {
            modules.pop();
            modules.push(counted(brick.clone(), Some(min), None, "map"));
            let declared = Kit::new(&modules, ModuleLayer::Volume).unwrap();
            let set: Vec<u32> = (0..plain.variants().len() as u32).filter(|&v| plain.variants()[v as usize].module == "brick").collect();
            let in_code = move |d: &Dual| vec![Global::Count { nodes: (0..d.nodes.len() as Node).collect(), set: set.clone(), min, max: d.nodes.len() as u32, offset: 0 }];
            let (mut a, mut b) = (m.clone(), m.clone());
            let by_data = relay(&mut a, &Rules { kit: &declared, recipes: vec![], globals: &none, growth: GROWTH }, &[change]).unwrap();
            let by_code = relay(&mut b, &Rules { kit: &plain, recipes: vec![], globals: &in_code, growth: GROWTH }, &[change]).unwrap();
            assert_eq!(by_data, by_code, "min {min}");
            assert_eq!((&a.modules, &a.wfc), (&b.modules, &b.wfc));
            match by_data {
                Ok(laid) => assert!(min == room + 1 && laid.area.r > 2, "grew past r 2: {}", laid.area.r),
                Err(u) => assert!(min > room + 1 && u.r == GROWTH.r_max && a.modules == m.modules, "the bake kept"),
            }
        }
    }
}
