//! A layer's modules as the solver takes them: their variants in (module id, turn, flip)
//! order, the table of which variant may stand beyond each face of which (`wfc::Compat`), and
//! the weights, ready for `Problem::new`. The variants and what mates are the content crate's
//! (`content::layer_variants`, `ModuleVariant::mates`); this only feeds them to the solver.
//! A map bakes a variant's key (module id, turn, flip), never its index here: `key` and
//! `index_of` go between the two. Contract: `docs/research/wfc-modules-format.md`.

use content::socket::Dir;
use content::{layer_variants, Content, DetailCount, Module, ModuleLayer, ModuleVariant};

use crate::volume::Dual;
use crate::wfc::local::Global;
use crate::wfc::{BuildError, Compat, Graph, Node, Problem, Sockets, Variant, MAX_VARIANTS, MAX_WEIGHT};

/// One layer's kit, built.
#[derive(Clone, Debug)]
pub struct Kit {
    layer: ModuleLayer,
    variants: Vec<ModuleVariant>,
    compat: Compat,
    weights: Vec<u32>,
    /// the volume modules' `count`s, each with the module's variants, by module id
    counts: Vec<(Vec<Variant>, DetailCount)>,
    /// by variant: does it carry on a face a tag one of the game's recipes forces (`Kit::of`)?
    /// Such a variant is laid only where a recipe forces its tag (`volume::domain`)
    recipe_only: Vec<bool>,
    /// the variants of `plain` modules, ascending: the solver's fall-back, drawn only where no
    /// tagged variant is left (`Problem::fall_back`), so a run of one family stays one family
    fallbacks: Vec<Variant>,
}

impl Kit {
    /// The kit of a layer from the game's modules, its variants that carry a tag one of the
    /// game's recipes of that layer forces kept for where a recipe forces it (`recipe_only`).
    pub fn of(content: &Content, layer: ModuleLayer) -> Result<Kit, BuildError> {
        let mut kit = Kit::new(content.modules.iter(), layer)?;
        let tags: Vec<&str> = content.recipes.iter().filter(|r| r.layer == layer).flat_map(|r| r.pattern.iter()).map(|n| n.tag.as_str()).filter(|t| !t.is_empty()).collect();
        kit.recipe_only = kit.variants.iter().map(|v| v.faces.iter().flatten().any(|t| tags.contains(&t.name.as_str()))).collect();
        Ok(kit)
    }

    /// The kit of a layer from these modules (in any order), or the solver's refusal: no
    /// variant at all, more than `MAX_VARIANTS`, or a module weighed 0 or past `MAX_WEIGHT`
    /// (`BuildError::Weight` of its first variant).
    pub fn new<'a>(
        modules: impl IntoIterator<Item = &'a Module>,
        layer: ModuleLayer,
    ) -> Result<Kit, BuildError> {
        let modules: Vec<&Module> = modules.into_iter().collect();
        let variants = layer_variants(modules.iter().copied(), layer);
        let n = u32::try_from(variants.len()).unwrap_or(u32::MAX);
        let dirs = layer.faces().len() as u8;
        let mut table = Compat::builder(n, dirs);
        if n == 0 || n > MAX_VARIANTS {
            // the solver's own refusal, before a table that size is filled
            return Err(table.build().expect_err("the solver refuses it"));
        }
        let authored = |id: &str| {
            modules
                .iter()
                .find(|m| m.layer == layer && m.id == id)
                .map_or(0, |m| m.weight)
        };
        if let Some(i) = variants
            .iter()
            .position(|v| !(1..=MAX_WEIGHT).contains(&authored(&v.module)))
        {
            return Err(BuildError::Weight(i as Variant));
        }
        let mut row = vec![];
        for dir in 0..dirs {
            for (m, a) in variants.iter().enumerate() {
                row.clear();
                row.extend((0..n).filter(|&o| a.mates(dir as usize, &variants[o as usize])));
                table.allow_row(dir, m as Variant, &row);
            }
        }
        let compat = table.build()?;
        let weights = variants.iter().map(|v| v.weight).collect();
        let plain = |id: &str| modules.iter().any(|m| m.layer == layer && m.id == id && m.plain);
        let fallbacks = (0..n).filter(|&v| plain(&variants[v as usize].module)).collect();
        // a volume module's `count`, over its variants (the detail layer's are its own rules')
        let mut counted: Vec<&Module> = modules
            .iter()
            .copied()
            .filter(|m| layer == ModuleLayer::Volume && m.layer == layer && m.count.is_some())
            .collect();
        counted.sort_by(|a, b| a.id.cmp(&b.id));
        counted.dedup_by(|a, b| a.id == b.id);
        let counts = counted
            .into_iter()
            .map(|m| {
                let set = (0..n).filter(|&v| variants[v as usize].module == m.id).collect();
                (set, m.count.clone().expect("counted"))
            })
            .collect();
        Ok(Kit {
            layer,
            variants,
            compat,
            weights,
            counts,
            recipe_only: vec![false; n as usize],
            fallbacks,
        })
    }

    /// The global constraints the kit's records declare over a map's nodes (volume layer;
    /// none on the others): for each module with a `count`, a `Global::Count` over the scope's
    /// nodes (`map`: all of them; `building`: each piece, `Dual::components`) and its variants,
    /// a missing `min` 0 and a missing `max` the scope's size; and when some module has `walk`,
    /// a `Global::Connected` per building over the variants walked through (`member`), each open
    /// on the faces its way of `walk` names, with no anchor: the walkable nodes of a building in
    /// one piece. Count before Connected, modules by id. None for the starter kit.
    pub fn declared_globals(&self, dual: &Dual) -> Vec<Global> {
        if self.layer != ModuleLayer::Volume {
            return vec![];
        }
        let member: Vec<Variant> = (0..self.variants.len() as Variant).filter(|&v| self.variants[v as usize].walk != 0).collect();
        if self.counts.is_empty() && member.is_empty() {
            return vec![];
        }
        let all: Vec<Node> = (0..dual.nodes.len() as Node).collect();
        let buildings = dual.components();
        let mut out = vec![];
        for (set, c) in &self.counts {
            let scopes: Vec<&Vec<Node>> = match c.scope.as_str() {
                "map" => vec![&all],
                "building" => buildings.iter().collect(),
                // the content check refuses any other
                _ => vec![],
            };
            for nodes in scopes {
                out.push(Global::Count {
                    nodes: nodes.clone(),
                    set: set.clone(),
                    min: c.min.unwrap_or(0),
                    max: c.max.unwrap_or(nodes.len() as u32),
                    offset: 0,
                });
            }
        }
        if !member.is_empty() {
            let mut sockets = Sockets::new(Dir::ALL.iter().map(|d| d.opposite().index() as u8).collect());
            for &v in &member {
                let walk = self.variants[v as usize].walk;
                let open: Vec<u8> = (0..Dir::ALL.len() as u8).filter(|d| walk >> d & 1 == 1).collect();
                sockets.open(v, &open);
            }
            for scope in buildings {
                out.push(Global::Connected { scope, member: member.clone(), sockets: sockets.clone(), anchors: vec![] });
            }
        }
        out
    }

    /// The kit with a broken table that lets every variant stand beyond every face of every
    /// other: an arc propagator that lets through what it shouldn't. Only the fuzz harness
    /// builds it (`wfc_fuzz::Fault::LooseCompat`), to prove its checker catches a solver bug.
    pub(crate) fn loosened(&self) -> Kit {
        let n = self.variants.len() as Variant;
        let mut table = Compat::builder(n, self.compat.dirs());
        let all: Vec<Variant> = (0..n).collect();
        for dir in 0..self.compat.dirs() {
            for m in 0..n {
                table.allow_row(dir, m, &all);
            }
        }
        Kit { compat: table.build().expect("the same size as the kit's own"), ..self.clone() }
    }

    pub fn layer(&self) -> ModuleLayer {
        self.layer
    }

    /// The variants, the solver's variant `i` the `i`th.
    pub fn variants(&self) -> &[ModuleVariant] {
        &self.variants
    }

    pub fn compat(&self) -> &Compat {
        &self.compat
    }

    pub fn weights(&self) -> &[u32] {
        &self.weights
    }

    /// Does variant `v` carry a tag one of the game's recipes forces, so it's laid only where a
    /// recipe forces it? (Never in a kit built from modules alone, `Kit::new`.)
    pub fn recipe_only(&self, v: Variant) -> bool {
        self.recipe_only.get(v as usize).copied().unwrap_or(false)
    }

    /// The variants of `plain` modules, the solver's fall-back (`Problem::fall_back`), ascending.
    pub fn fallbacks(&self) -> &[Variant] {
        &self.fallbacks
    }

    /// A problem over `graph`, whose directions are the layer's faces (volume: north, east,
    /// south, west, up, down), the plain variants its fall-backs.
    pub fn problem(&self, graph: Graph) -> Result<Problem, BuildError> {
        let mut p = Problem::new(graph, self.compat.clone(), self.weights.clone())?;
        p.fall_back(&self.fallbacks)?;
        Ok(p)
    }

    /// What a map bakes for the solver's variant `v`: (module id, turn, flip).
    pub fn key(&self, v: Variant) -> Option<(&str, u8, bool)> {
        self.variants.get(v as usize).map(ModuleVariant::key)
    }

    /// The solver's variant for a baked key: the variant itself, or, for a (turn, flip) the
    /// kit dropped as the same as another, the kept one equal to it. None for a module the kit
    /// hasn't (a stale id) or a key no variant of it makes.
    pub fn index_of(&self, module: &str, turn: u8, flip: bool) -> Option<Variant> {
        let start = self
            .variants
            .partition_point(|v| v.module.as_str() < module);
        let mine = &self.variants
            [start..start + self.variants[start..].partition_point(|v| v.module == module)];
        let found = match mine
            .iter()
            .position(|v| (v.turn, v.flip) == (turn % 4, flip))
        {
            Some(i) => Some(i),
            None => {
                // the first kept variant is the record as written (turn 0, no flip)
                let want = mine.first()?.tuple()?.variant(turn, flip);
                mine.iter().position(|v| v.tuple().as_ref() == Some(&want))
            }
        };
        found.map(|i| (start + i) as Variant)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wfc::{bits, solve, Budgets, Solver, Status, MAX_VARIANT_WEIGHT, WEIGHT_SCALE};
    use content::{MODULE_MAX_VARIANTS, MODULE_MAX_WEIGHT, MODULE_WEIGHT_SCALE};

    fn module(json: &str) -> Module {
        serde_json::from_str(json).unwrap()
    }

    const CORNER: &str = r#"{ "id": "wall_outer_corner", "layer": "volume", "mesh": "models/wall_outer_corner.glb", "weight": 2, "mirror": true,
        "occupancy": { "low": "0001", "high": "0000" }, "tags": { "east": "stone", "south": "stone" } }"#;
    const RUN: &str = r#"{ "id": "wall_run", "layer": "volume", "mesh": "models/wall_run.glb", "weight": 1, "mirror": true,
        "occupancy": { "low": "0011", "high": "0000" }, "tags": { "west": "stone", "east": "stone" } }"#;

    /// A plain volume module.
    fn plain(id: &str, low: &str, high: &str) -> Module {
        module(&format!(
            r#"{{ "id": "{id}", "layer": "volume", "mesh": "", "weight": 1, "mirror": true, "plain": true,
            "occupancy": {{ "low": "{low}", "high": "{high}" }} }}"#
        ))
    }

    /// The research note's closed sample kit (finding 33): the worked example and the plain
    /// modules around it.
    fn sample() -> Vec<Module> {
        vec![
            plain("air", "0000", "0000"),
            plain("solid", "1111", "1111"),
            plain("ground_flat", "1111", "0000"),
            plain("ground_corner", "1111", "0001"),
            plain("ground_run", "1111", "0011"),
            plain("pillar_corner", "0001", "0000"),
            plain("pillar_run", "0011", "0000"),
            module(CORNER),
            module(RUN),
        ]
    }

    fn allowed(k: &Kit, dir: u8, m: Variant) -> Vec<Variant> {
        bits::ones(k.compat().allowed(dir, m)).collect()
    }

    #[test]
    fn the_content_limits_are_the_solvers() {
        assert_eq!(MODULE_MAX_VARIANTS, MAX_VARIANTS);
        assert_eq!(MODULE_MAX_WEIGHT, MAX_WEIGHT);
        assert_eq!(MODULE_WEIGHT_SCALE, WEIGHT_SCALE);
    }

    #[test]
    fn the_worked_example_builds_its_table() {
        let k = Kit::new(&[module(RUN), module(CORNER)], ModuleLayer::Volume).unwrap();
        let keys: Vec<(&str, u8, bool)> = (0..8).map(|v| k.key(v).unwrap()).collect();
        assert_eq!(
            keys,
            (0..4)
                .map(|t| ("wall_outer_corner", t, false))
                .chain((0..4).map(|t| ("wall_run", t, false)))
                .collect::<Vec<_>>()
        );
        assert_eq!(k.weights(), [420, 420, 420, 420, 210, 210, 210, 210]);
        assert_eq!(k.key(8), None);
        assert_eq!((k.compat().variants(), k.compat().dirs()), (8, 6));
        // corner (0, 0) east: the run (0, 0), whose west face it meets; and back
        assert!(allowed(&k, 1, 0).contains(&4), "{:?}", allowed(&k, 1, 0));
        assert!(allowed(&k, 3, 4).contains(&0), "{:?}", allowed(&k, 3, 4));
        // corner south: the run turned three times
        assert!(allowed(&k, 2, 0).contains(&7));
        // the table is symmetric: m allows o through d exactly when o allows m back
        for d in 0..6u8 {
            for m in 0..8 {
                for o in allowed(&k, d, m) {
                    assert!(
                        allowed(&k, ModuleLayer::Volume.opposite(d as usize) as u8, o).contains(&m)
                    );
                }
            }
        }
        // and holds what the variants say, no more
        for d in 0..6 {
            for m in 0..8 {
                let want: Vec<Variant> = (0..8)
                    .filter(|&o| k.variants()[m as usize].mates(d, &k.variants()[o as usize]))
                    .collect();
                assert_eq!(allowed(&k, d as u8, m), want);
            }
        }
    }

    #[test]
    fn a_kit_doesnt_depend_on_the_modules_order() {
        let a = Kit::new(&sample(), ModuleLayer::Volume).unwrap();
        let b = Kit::new(sample().iter().rev(), ModuleLayer::Volume).unwrap();
        assert_eq!(
            (a.variants(), a.compat(), a.weights()),
            (b.variants(), b.compat(), b.weights())
        );
        // the research note's count: three symmetric modules of one variant, six of four
        assert_eq!(a.variants().len(), 27);
    }

    /// A module added to a kit moves the indices, never the keys of the others' variants.
    #[test]
    fn adding_a_module_keeps_the_others_keys() {
        let before = Kit::new(&[module(CORNER), module(RUN)], ModuleLayer::Volume).unwrap();
        let mut more = sample();
        more.push(plain("aaa_first", "0111", "0000"));
        let after = Kit::new(&more, ModuleLayer::Volume).unwrap();
        for v in 0..before.variants().len() as Variant {
            let (id, turn, flip) = before.key(v).unwrap();
            let w = after.index_of(id, turn, flip).unwrap();
            assert_eq!(after.key(w), Some((id, turn, flip)));
            assert_eq!(
                after.variants()[w as usize].tuple(),
                before.variants()[v as usize].tuple()
            );
            assert_eq!(after.weights()[w as usize], before.weights()[v as usize]);
        }
        assert_ne!(
            after.index_of("wall_outer_corner", 0, false),
            before.index_of("wall_outer_corner", 0, false)
        );
    }

    /// A key the kit dropped (a mirror that's a turn) finds the kept variant equal to it; an
    /// unknown module finds none.
    #[test]
    fn a_dropped_key_finds_its_equal() {
        let k = Kit::new(&sample(), ModuleLayer::Volume).unwrap();
        // the corner's mirror is its first turn
        assert_eq!(
            k.index_of("wall_outer_corner", 0, true),
            k.index_of("wall_outer_corner", 1, false)
        );
        // the run's mirror is itself; a full turn is no turn
        assert_eq!(
            k.index_of("wall_run", 0, true),
            k.index_of("wall_run", 0, false)
        );
        assert_eq!(
            k.index_of("wall_run", 4, false),
            k.index_of("wall_run", 0, false)
        );
        // air is the same every way
        let air = k.index_of("air", 0, false).unwrap();
        assert_eq!(k.index_of("air", 3, true), Some(air));
        assert_eq!(k.index_of("no_such", 0, false), None);
        assert_eq!(k.index_of("zzz", 0, false), None);
    }

    #[test]
    fn too_many_variants_or_a_bad_weight_is_the_solvers_refusal() {
        // 1,025 lopsided modules of four variants each: 4,100
        let many: Vec<Module> = (0..1025)
            .map(|i| module(&format!(r#"{{ "id": "m{i:04}", "layer": "volume", "mesh": "m.glb", "weight": 1, "occupancy": {{ "low": "0001", "high": "0000" }} }}"#)))
            .collect();
        assert_eq!(
            Kit::new(&many, ModuleLayer::Volume).unwrap_err(),
            BuildError::Variants(4100)
        );
        assert_eq!(
            Kit::new(&[], ModuleLayer::Volume).unwrap_err(),
            BuildError::NoVariants
        );
        assert_eq!(
            Kit::new(&sample(), ModuleLayer::Stroke).unwrap_err(),
            BuildError::NoVariants
        );
        // a weight of 0, or past MAX_WEIGHT: the first variant of that module (the corner's are 0 to 3)
        let weighed = |id: &str, w: u32| {
            let ms: Vec<Module> = [module(CORNER), module(RUN)]
                .into_iter()
                .map(|m| {
                    if m.id == id {
                        Module { weight: w, ..m }
                    } else {
                        m
                    }
                })
                .collect();
            Kit::new(&ms, ModuleLayer::Volume).map(|_| ())
        };
        assert_eq!(weighed("wall_outer_corner", 0), Err(BuildError::Weight(0)));
        assert_eq!(weighed("wall_run", 0), Err(BuildError::Weight(4)));
        // past the limit, though shared by four it would fit the solver's
        assert_eq!(
            weighed("wall_run", MAX_WEIGHT + 1),
            Err(BuildError::Weight(4))
        );
        const { assert!((MAX_WEIGHT + 1) * WEIGHT_SCALE / 4 <= MAX_VARIANT_WEIGHT) };
        assert_eq!(weighed("wall_run", MAX_WEIGHT), Ok(()));
        // and the solver refuses a graph of more directions than the kit's faces
        let k = Kit::new(&sample(), ModuleLayer::Volume).unwrap();
        assert_eq!(
            k.problem(Graph::builder(1, 7).build().unwrap()).err(),
            Some(BuildError::Dir(6))
        );
    }

    /// Dual nodes `w` by `d` across and `h` high, joined through the six faces.
    fn grid(w: u32, d: u32, h: u32) -> Graph {
        let at = |x: u32, z: u32, y: u32| (y * d + z) * w + x;
        let mut g = Graph::builder(w * d * h, 6);
        for y in 0..h {
            for z in 0..d {
                for x in 0..w {
                    let i = at(x, z, y);
                    if x + 1 < w {
                        g.edge(i, at(x + 1, z, y), 1).edge(at(x + 1, z, y), i, 3);
                    }
                    if z + 1 < d {
                        g.edge(i, at(x, z + 1, y), 2).edge(at(x, z + 1, y), i, 0);
                    }
                    if y + 1 < h {
                        g.edge(i, at(x, z, y + 1), 4).edge(at(x, z, y + 1), i, 5);
                    }
                }
            }
        }
        g.build().unwrap()
    }

    /// The sample kit solves a small block of nodes over solid ground around a pinned corner, the same for the
    /// same seed, and every pair of neighbours in the answer mates.
    #[test]
    fn a_kit_solves_with_a_fixed_seed() {
        let k = Kit::of(
            &{
                let mut c = Content::default();
                for m in sample() {
                    c.modules.put(m, content::Space::Content);
                }
                c
            },
            ModuleLayer::Volume,
        )
        .unwrap();
        let corner = k.index_of("wall_outer_corner", 0, false).unwrap();
        let ground = k.index_of("solid", 0, false).unwrap();
        let problem = || {
            let mut p = k.problem(grid(4, 4, 3)).unwrap();
            p.pin(32 + 5, &[corner]).unwrap(); // the top layer, node (1, 1), on a ground corner
            for i in 0..16 {
                p.pin(i, &[ground]).unwrap();
            }
            p
        };
        let a = solve(problem(), 7, Budgets::default())
            .unwrap()
            .expect("the sample kit solves");
        let b = solve(problem(), 7, Budgets::default()).unwrap().unwrap();
        assert_eq!(a, b);
        assert_eq!(a.variants[37], corner);
        assert_eq!(
            k.key(a.variants[21]),
            Some(("ground_corner", 0, false)),
            "the block under the corner"
        );
        assert!(a.variants[..16].iter().all(|&v| v == ground));
        let g = grid(4, 4, 3);
        for n in 0..g.nodes() {
            for e in g.out(n) {
                let (x, y) = (
                    &k.variants()[a.variants[n as usize] as usize],
                    &k.variants()[a.variants[e.to as usize] as usize],
                );
                assert!(
                    x.mates(e.dir as usize, y),
                    "{:?} {} {:?}",
                    x.key(),
                    e.dir,
                    y.key()
                );
            }
        }
        // the corner's east neighbour carries a west face of 01.00: a pillar or a wall run's
        let east = &k.variants()[a.variants[38] as usize];
        assert!(
            [
                "pillar_run",
                "wall_run",
                "pillar_corner",
                "wall_outer_corner"
            ]
            .contains(&east.module.as_str()),
            "{:?}",
            east.key()
        );
        // sliced, it ends the same
        let mut s = Solver::new(problem(), 7, Budgets::default()).unwrap();
        while s.run(3) == Status::Paused {}
        assert_eq!(s.solution(), Some(&a));
    }
}
