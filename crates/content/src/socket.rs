//! What a module's faces are, and which faces meet (WFC): the shapes derived from a volume
//! module's occupancy, the tags on its faces, and the quarter turn and the mirror that make its
//! variants. Pure: no maps, no solver. The contract is `docs/research/wfc-modules-format.md`
//! (findings 22 to 30).
//!
//! A volume module fills a dual node: the corner shared by four cells, two slabs high. Its
//! eight blocks are each slab's north-west, north-east, south-west and south-east, low slab
//! first, held in one byte (bit `slab * 4 + position`). North is toward smaller z, east toward
//! larger x, a turn is a quarter turn clockwise seen from above, and a variant is mirrored
//! (east and west swapped) before it's turned, as a laid tile's `flip` and `turn` are.

use std::fmt;

use crate::module::{Faces, Module, ModuleLayer};

/// A block's place in its slab.
pub const NW: usize = 0;
pub const NE: usize = 1;
pub const SW: usize = 2;
pub const SE: usize = 3;

/// Where a quarter turn moves each place (`nw -> ne -> se -> sw -> nw`).
const TURN: [usize; 4] = [NE, SE, NW, SW];
/// Where the mirror moves each place (the columns swap).
const MIRROR: [usize; 4] = [NE, NW, SE, SW];

/// A face of a volume module, numbered as the solver's directions.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Dir {
    North,
    East,
    South,
    West,
    Up,
    Down,
}

impl Dir {
    pub const ALL: [Dir; 6] = [
        Dir::North,
        Dir::East,
        Dir::South,
        Dir::West,
        Dir::Up,
        Dir::Down,
    ];

    pub fn index(self) -> usize {
        self as usize
    }

    pub fn name(self) -> &'static str {
        ["north", "east", "south", "west", "up", "down"][self.index()]
    }

    pub fn from_name(name: &str) -> Option<Dir> {
        Dir::ALL.into_iter().find(|d| d.name() == name)
    }

    /// The face it meets on the neighbour that way.
    pub fn opposite(self) -> Dir {
        Dir::ALL[[2, 3, 0, 1, 5, 4][self.index()]]
    }

    /// North, east, south or west.
    pub fn is_side(self) -> bool {
        self.index() < 4
    }

    /// Where a quarter turn moves this face (north to east; up and down stay).
    pub fn turned(self) -> Dir {
        if self.is_side() {
            Dir::ALL[(self.index() + 1) % 4]
        } else {
            self
        }
    }

    /// Where the mirror moves this face (east and west swap).
    pub fn mirrored(self) -> Dir {
        match self {
            Dir::East => Dir::West,
            Dir::West => Dir::East,
            d => d,
        }
    }

    /// The two blocks a side face shows, left then right as seen from outside looking at it.
    fn pair(self) -> (usize, usize) {
        match self {
            Dir::North => (NE, NW),
            Dir::East => (SE, NE),
            Dir::South => (SW, SE),
            Dir::West => (NW, SW),
            Dir::Up | Dir::Down => unreachable!("a plan face has no pair"),
        }
    }
}

/// The eight blocks as one byte, from the record's two strings; none unless they're four of `0`
/// and `1` each.
pub fn occupancy_code(m: &Module) -> Option<u8> {
    let bits = m.occupancy.as_ref()?.bits()?;
    Some(
        bits.iter()
            .enumerate()
            .fold(0, |code, (i, &b)| code | (u8::from(b) << i)),
    )
}

/// The two strings of a code, as a record writes them: `("0001", "0000")`.
pub fn occupancy_strings(code: u8) -> (String, String) {
    let slab = |s: u8| {
        (0..4)
            .map(|p| {
                if code >> (s * 4 + p) & 1 == 1 {
                    '1'
                } else {
                    '0'
                }
            })
            .collect()
    };
    (slab(0), slab(1))
}

fn moved(code: u8, to: [usize; 4]) -> u8 {
    let mut out = 0;
    for slab in 0..2 {
        for (p, place) in to.into_iter().enumerate() {
            if code >> (slab * 4 + p) & 1 == 1 {
                out |= 1 << (slab * 4 + place);
            }
        }
    }
    out
}

/// The blocks turned a quarter clockwise.
pub fn turn_code(code: u8) -> u8 {
    moved(code, TURN)
}

/// The blocks mirrored (east and west swapped).
pub fn mirror_code(code: u8) -> u8 {
    moved(code, MIRROR)
}

/// The class of a code: the smallest of its images under the turns (and the mirror, if
/// `mirror`). Two codes are the same class when one module covers both.
pub fn class_key(code: u8, mirror: bool) -> u8 {
    let mut best = code;
    for start in if mirror {
        vec![code, mirror_code(code)]
    } else {
        vec![code]
    } {
        let mut c = start;
        for _ in 0..4 {
            best = best.min(c);
            c = turn_code(c);
        }
    }
    best
}

/// A face's shape, derived from the blocks. A side face (`s:LL.HH`) shows two blocks of each
/// slab, low then high, left to right as seen from outside (bit 0 low left, 1 low right, 2 high
/// left, 3 high right); a plan face (`p:abcd`) shows a whole slab from above, `nw ne sw se`
/// (bit 0 is `nw`): up the high slab, down the low one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Shape {
    Side(u8),
    Plan(u8),
}

impl Shape {
    /// The shape of a code's face `dir`.
    pub fn of(code: u8, dir: Dir) -> Shape {
        let slab = |s: usize| (code >> (s * 4)) & 0xf;
        match dir {
            Dir::Up => Shape::Plan(slab(1)),
            Dir::Down => Shape::Plan(slab(0)),
            side => {
                let (l, r) = side.pair();
                let bit = |s: usize, p: usize| (slab(s) >> p) & 1;
                Shape::Side(bit(0, l) | bit(0, r) << 1 | bit(1, l) << 2 | bit(1, r) << 3)
            }
        }
    }

    /// Whether two faces fit, face to face: side faces when one is the other with each slab's
    /// pair swapped (what is left from one side is right from the other), plan faces when equal.
    pub fn mates(self, other: Shape) -> bool {
        match (self, other) {
            (Shape::Side(a), Shape::Side(b)) => b == (a & 0b0101) << 1 | (a & 0b1010) >> 1,
            (Shape::Plan(a), Shape::Plan(b)) => a == b,
            _ => false,
        }
    }
}

impl fmt::Display for Shape {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let b = |v: u8, i: u8| (v >> i) & 1;
        match *self {
            Shape::Side(v) => write!(f, "s:{}{}.{}{}", b(v, 0), b(v, 1), b(v, 2), b(v, 3)),
            Shape::Plan(v) => write!(f, "p:{}{}{}{}", b(v, 0), b(v, 1), b(v, 2), b(v, 3)),
        }
    }
}

/// A chiral tag's hand: a `+` face meets only a `-` face of the same name.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Sign {
    Plus,
    Minus,
}

impl Sign {
    fn flipped(self) -> Sign {
        match self {
            Sign::Plus => Sign::Minus,
            Sign::Minus => Sign::Plus,
        }
    }
}

/// A tag (or socket) on a face: `name`, then `+` or `-` if it's chiral, then `@k` on up and
/// down for the way its profile points (0 north, 1 east, 2 south, 3 west): `stone`, `edge+`,
/// `cap@1`, `rim-@3`.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Tag {
    pub name: String,
    pub sign: Option<Sign>,
    pub rot: Option<u8>,
}

/// What a tag is, for the messages that refuse one.
pub const TAG_GRAMMAR: &str = "a name of a-z, 0-9 and _ starting with a letter, then + or - if it's chiral, then @0 to @3 on up and down";

impl Tag {
    /// The tag a text says, if it is one (wherever it is: `parse_on` says where `@k` may go).
    pub fn parse(text: &str) -> Option<Tag> {
        let (head, rot) = match text.split_once('@') {
            Some((head, k)) => (
                head,
                Some(["0", "1", "2", "3"].iter().position(|d| *d == k)? as u8),
            ),
            None => (text, None),
        };
        let (name, sign) = if let Some(name) = head.strip_suffix('+') {
            (name, Some(Sign::Plus))
        } else if let Some(name) = head.strip_suffix('-') {
            (name, Some(Sign::Minus))
        } else {
            (head, None)
        };
        let mut chars = name.chars();
        let first = chars.next().is_some_and(|c| c.is_ascii_lowercase());
        if !first || !chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_') {
            return None;
        }
        Some(Tag {
            name: name.to_string(),
            sign,
            rot,
        })
    }

    /// The tag a text says on the face named `face`, or what's wrong with it.
    pub fn parse_on(face: &str, text: &str) -> Result<Tag, String> {
        let tag =
            Tag::parse(text).ok_or_else(|| format!("\"{text}\" is not a tag ({TAG_GRAMMAR})"))?;
        if tag.rot.is_some() && !matches!(face, "up" | "down") {
            return Err(format!(
                "\"{text}\": @k points a profile on up and down only"
            ));
        }
        Ok(tag)
    }

    /// The tag on the mirrored face: its sign flips, and `@k` points the mirrored way.
    pub fn mirrored(&self) -> Tag {
        Tag {
            name: self.name.clone(),
            sign: self.sign.map(Sign::flipped),
            rot: self.rot.map(|k| (4 - k) % 4),
        }
    }

    /// The tag on the face turned a quarter clockwise: `@k` turns with it.
    pub fn turned(&self) -> Tag {
        Tag {
            name: self.name.clone(),
            sign: self.sign,
            rot: self.rot.map(|k| (k + 1) % 4),
        }
    }

    /// Whether two tags meet face to face: the same name, both unsigned or of opposite signs,
    /// and the same `@k` (or none on both).
    pub fn mates(&self, other: &Tag) -> bool {
        let signs = match (self.sign, other.sign) {
            (None, None) => true,
            (Some(a), Some(b)) => a != b,
            _ => false,
        };
        self.name == other.name && signs && self.rot == other.rot
    }
}

impl fmt::Display for Tag {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(&self.name)?;
        match self.sign {
            Some(Sign::Plus) => f.write_str("+")?,
            Some(Sign::Minus) => f.write_str("-")?,
            None => {}
        }
        if let Some(k) = self.rot {
            write!(f, "@{k}")?;
        }
        Ok(())
    }
}

/// Whether two faces' tags meet on a layer. A face with no tag meets anything on the volume
/// layer; the other layers have a socket on every face, so a missing one meets nothing. A
/// detail socket is a set of words (`rail|post`, `module::socket_set`): two meet when they
/// share a word.
pub fn tags_mate(layer: ModuleLayer, a: Option<&Tag>, b: Option<&Tag>) -> bool {
    match (a, b) {
        (Some(a), Some(b)) if layer == ModuleLayer::Detail => {
            a.name.split('|').any(|w| b.name.split('|').any(|x| x == w))
        }
        (Some(a), Some(b)) => a.mates(b),
        _ => layer == ModuleLayer::Volume,
    }
}

/// What's wrong with the tags (`kind` "tags") or sockets ("sockets") of a record, one line
/// each as the content check says them. Empty texts and faces the layer hasn't are left to
/// `Module::problems`.
pub fn tag_problems(kind: &str, faces: &Faces) -> Vec<String> {
    let mut out = vec![];
    for (face, text) in faces.ordered() {
        if text.is_empty() || !crate::module::FACES.contains(&face) {
            continue;
        }
        if let Err(e) = Tag::parse_on(face, text) {
            out.push(format!("{kind} {face}: {e}"));
        }
    }
    out
}

/// A volume module as the solver sees one variant: its blocks and the tags of its six faces
/// (by `Dir`). Two variants are the same when their tuples are equal.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Tuple {
    pub occupancy: u8,
    pub tags: [Option<Tag>; 6],
}

impl Tuple {
    /// A volume module's tuple as written (unturned, unmirrored); none for another layer or a
    /// record the content check refuses (bad occupancy, a tag that isn't one).
    pub fn of(m: &Module) -> Option<Tuple> {
        if m.layer != ModuleLayer::Volume {
            return None;
        }
        let occupancy = occupancy_code(m)?;
        let mut tags: [Option<Tag>; 6] = Default::default();
        for (face, text) in m.tags.ordered() {
            tags[Dir::from_name(face)?.index()] = Some(Tag::parse_on(face, text).ok()?);
        }
        Some(Tuple { occupancy, tags })
    }

    pub fn tag(&self, dir: Dir) -> Option<&Tag> {
        self.tags[dir.index()].as_ref()
    }

    pub fn shape(&self, dir: Dir) -> Shape {
        Shape::of(self.occupancy, dir)
    }

    /// Turned a quarter clockwise.
    pub fn turned(&self) -> Tuple {
        let mut tags: [Option<Tag>; 6] = Default::default();
        for d in Dir::ALL {
            tags[d.turned().index()] = self.tag(d).map(Tag::turned);
        }
        Tuple {
            occupancy: turn_code(self.occupancy),
            tags,
        }
    }

    /// Mirrored: east and west swap, the blocks' columns swap, every sign flips and every `@k`
    /// points the mirrored way.
    pub fn mirrored(&self) -> Tuple {
        let mut tags: [Option<Tag>; 6] = Default::default();
        for d in Dir::ALL {
            tags[d.mirrored().index()] = self.tag(d).map(Tag::mirrored);
        }
        Tuple {
            occupancy: mirror_code(self.occupancy),
            tags,
        }
    }

    /// Variant `(turn, flip)`: mirrored first if `flip`, then turned `turn` quarters.
    pub fn variant(&self, turn: u8, flip: bool) -> Tuple {
        let mut out = if flip { self.mirrored() } else { self.clone() };
        for _ in 0..turn % 4 {
            out = out.turned();
        }
        out
    }

    /// Whether `other`, the neighbour this way, fits against this face: the shapes fit and the
    /// tags meet (volume layer). A kit's `not_next_to` is checked on top of this.
    pub fn mates(&self, dir: Dir, other: &Tuple) -> bool {
        let back = dir.opposite();
        self.shape(dir).mates(other.shape(back))
            && tags_mate(ModuleLayer::Volume, self.tag(dir), other.tag(back))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::module::Occupancy;

    fn tag(s: &str) -> Tag {
        Tag::parse(s).unwrap_or_else(|| panic!("{s} is a tag"))
    }

    fn tuple(code: u8, tags: &[(Dir, &str)]) -> Tuple {
        let mut t = Tuple {
            occupancy: code,
            tags: Default::default(),
        };
        for (d, s) in tags {
            t.tags[d.index()] = Some(tag(s));
        }
        t
    }

    fn module(json: &str) -> Module {
        serde_json::from_str(json).unwrap()
    }

    // the worked example of the design (section 6), as its records say it
    const CORNER: &str = r#"{ "id": "wall_outer_corner", "layer": "volume", "mesh": "models/wall_outer_corner.glb", "weight": 2, "mirror": true,
        "occupancy": { "low": "0001", "high": "0000" }, "tags": { "east": "stone", "south": "stone" } }"#;
    const RUN: &str = r#"{ "id": "wall_run", "layer": "volume", "mesh": "models/wall_run.glb", "weight": 1, "mirror": true,
        "occupancy": { "low": "0011", "high": "0000" }, "tags": { "west": "stone", "east": "stone" } }"#;

    fn faces(t: &Tuple) -> Vec<String> {
        Dir::ALL.iter().map(|&d| t.shape(d).to_string()).collect()
    }

    /// Fixtures for the identities: asymmetric and symmetric blocks, a chiral side tag, rotation
    /// indices, and both on one face.
    fn fixtures() -> Vec<Tuple> {
        let lopsided = 0b0110_0001; // low `1000`, high `0110`
        vec![
            tuple(
                lopsided,
                &[
                    (Dir::East, "edge+"),
                    (Dir::North, "stone"),
                    (Dir::Up, "rim-@3"),
                    (Dir::Down, "cap@1"),
                ],
            ),
            tuple(lopsided, &[(Dir::West, "edge-"), (Dir::Up, "cap@2")]),
            tuple(0b0000_1111, &[(Dir::Up, "cap@0")]),
            tuple(0b1111_0000, &[]),
            tuple(0b0011_0001, &[(Dir::South, "edge+"), (Dir::Down, "rim+")]),
        ]
    }

    #[test]
    fn tags_read_and_print_back() {
        for s in ["stone", "edge+", "edge-", "cap@1", "rim-@3", "a1_b+@0", "x"] {
            assert_eq!(tag(s).to_string(), s);
        }
        assert_eq!(
            tag("rim-@3"),
            Tag {
                name: "rim".into(),
                sign: Some(Sign::Minus),
                rot: Some(3)
            }
        );
        for bad in [
            "", "Stone", "1x", "_x", "edge+-", "edge++", "cap@4", "cap@", "cap@01", "@1", "+",
            "ca p", "été", "cap@1+", "a@1@2",
        ] {
            assert_eq!(Tag::parse(bad), None, "{bad:?} is no tag");
        }
    }

    #[test]
    fn a_rotation_index_goes_on_up_and_down_only() {
        assert_eq!(Tag::parse_on("up", "cap@1"), Ok(tag("cap@1")));
        assert_eq!(Tag::parse_on("down", "rim-@3"), Ok(tag("rim-@3")));
        assert_eq!(Tag::parse_on("east", "edge+"), Ok(tag("edge+")));
        assert_eq!(
            Tag::parse_on("east", "cap@1"),
            Err(r#""cap@1": @k points a profile on up and down only"#.to_string())
        );
        assert_eq!(
            Tag::parse_on("north", "Stone"),
            Err(format!(r#""Stone" is not a tag ({TAG_GRAMMAR})"#))
        );
        let faces = Faces(
            [
                ("east", "cap@1"),
                ("up", "cap@1"),
                ("north", "Stone"),
                ("south", ""),
                ("top", "x@9"),
            ]
            .into_iter()
            .map(|(k, v)| (k.into(), v.into()))
            .collect(),
        );
        assert_eq!(
            tag_problems("tags", &faces),
            [
                format!(r#"tags north: "Stone" is not a tag ({TAG_GRAMMAR})"#),
                r#"tags east: "cap@1": @k points a profile on up and down only"#.to_string()
            ]
        );
    }

    #[test]
    fn a_tag_turns_and_mirrors() {
        assert_eq!(tag("rim-@3").mirrored(), tag("rim+@1"));
        assert_eq!(tag("cap@1").mirrored(), tag("cap@3"));
        assert_eq!(tag("cap@0").mirrored(), tag("cap@0"));
        assert_eq!(tag("cap@2").mirrored(), tag("cap@2"));
        assert_eq!(tag("edge+").mirrored(), tag("edge-"));
        assert_eq!(tag("stone").mirrored(), tag("stone"));
        assert_eq!(tag("cap@1").turned(), tag("cap@2"));
        assert_eq!(tag("cap@3").turned(), tag("cap@0"));
        assert_eq!(tag("edge+").turned(), tag("edge+"));
        for s in ["stone", "edge+", "rim-@3", "cap@0", "cap@1", "cap@2"] {
            let t = tag(s);
            assert_eq!(t.mirrored().mirrored(), t, "{s}");
            assert_eq!(t.turned().turned().turned().turned(), t, "{s}");
            // a mirror after one turn is three turns after a mirror
            assert_eq!(
                t.turned().mirrored(),
                t.mirrored().turned().turned().turned(),
                "{s}"
            );
        }
    }

    #[test]
    fn tags_meet_by_name_opposite_sign_and_equal_index() {
        let meet = |a: &str, b: &str| tags_mate(ModuleLayer::Volume, Some(&tag(a)), Some(&tag(b)));
        assert!(meet("stone", "stone"));
        assert!(!meet("stone", "brick"));
        assert!(meet("edge+", "edge-") && meet("edge-", "edge+"));
        assert!(!meet("edge+", "edge+") && !meet("edge-", "edge-"));
        assert!(!meet("edge+", "edge") && !meet("edge", "edge-"));
        assert!(!meet("edge+", "rim-"));
        assert!(meet("cap@1", "cap@1") && !meet("cap@1", "cap@2") && !meet("cap@1", "cap"));
        assert!(meet("rim-@3", "rim+@3") && !meet("rim-@3", "rim-@3"));
        // no tag meets anything, on the volume layer only
        assert!(tags_mate(ModuleLayer::Volume, Some(&tag("edge")), None));
        assert!(tags_mate(ModuleLayer::Volume, None, Some(&tag("edge+"))));
        assert!(tags_mate(ModuleLayer::Volume, None, None));
        for layer in [ModuleLayer::Stroke, ModuleLayer::Detail] {
            assert!(tags_mate(layer, Some(&tag("rail")), Some(&tag("rail"))));
            assert!(!tags_mate(layer, Some(&tag("rail")), None));
            assert!(!tags_mate(layer, None, Some(&tag("rail"))));
            assert!(!tags_mate(layer, None, None));
        }
    }

    /// A stroke module with a socket missing meets nothing on that face (a closed side: the
    /// chain doesn't go on that way), where a volume module with a tag missing meets anything.
    #[test]
    fn a_missing_socket_off_the_volume_layer_meets_nothing() {
        let rail = module(
            r#"{ "id": "rail", "layer": "stroke", "style": "fence", "mesh": "models/rail.glb", "weight": 1, "sockets": { "west": "rail" } }"#,
        );
        let socket = |face: &str| {
            rail.sockets
                .get(face)
                .map(|s| Tag::parse_on(face, s).unwrap())
        };
        assert!(tags_mate(
            ModuleLayer::Stroke,
            socket("west").as_ref(),
            socket("west").as_ref()
        ));
        assert!(!tags_mate(
            ModuleLayer::Stroke,
            socket("east").as_ref(),
            socket("west").as_ref()
        ));
        assert!(rail.problems(&|_| true).is_empty());
        assert_eq!(
            Tuple::of(&rail),
            None,
            "a stroke module has no volume tuple"
        );
        // the same face missing on a volume module is the absent tag, which meets
        let corner = Tuple::of(&module(CORNER)).unwrap();
        assert_eq!(corner.tag(Dir::North), None);
        assert!(tags_mate(
            ModuleLayer::Volume,
            corner.tag(Dir::North),
            Some(&tag("stone"))
        ));
    }

    #[test]
    fn faces_turn_and_mirror() {
        for d in Dir::ALL {
            assert_eq!(d.opposite().opposite(), d);
            assert_eq!(d.mirrored().mirrored(), d);
            assert_eq!(d.turned().turned().turned().turned(), d);
        }
        assert_eq!(Dir::North.turned(), Dir::East);
        assert_eq!(Dir::West.turned(), Dir::North);
        assert_eq!(Dir::Up.turned(), Dir::Up);
        assert_eq!(Dir::East.mirrored(), Dir::West);
        assert_eq!(Dir::North.mirrored(), Dir::North);
        assert_eq!(Dir::ALL.map(|d| d.opposite().index()), [2, 3, 0, 1, 5, 4]);
        assert_eq!(
            Dir::ALL.map(|d| Dir::from_name(d.name())),
            Dir::ALL.map(Some)
        );
    }

    #[test]
    fn four_turns_and_two_mirrors_give_the_tuple_back() {
        for x in fixtures() {
            let mut t = x.clone();
            for _ in 0..4 {
                t = t.turned();
            }
            assert_eq!(t, x, "four turns");
            assert_eq!(x.mirrored().mirrored(), x, "two mirrors");
            assert_eq!(x.variant(4, false), x);
            // the dihedral law: a turn after a mirror is a mirror after three turns
            assert_eq!(x.mirrored().turned(), x.variant(3, false).mirrored());
            assert_eq!(x.variant(1, true), x.variant(3, false).mirrored());
        }
        // the lopsided fixture is moved by every turn, so the steps aren't all the identity
        let x = &fixtures()[0];
        let steps: Vec<Tuple> = (0..4)
            .map(|t| x.variant(t, false))
            .chain((0..4).map(|t| x.variant(t, true)))
            .collect();
        for (i, a) in steps.iter().enumerate() {
            for b in &steps[i + 1..] {
                assert_ne!(a, b);
            }
        }
        // signs and indices move as the faces do: up `rim-@3` turns to `rim-@0`, mirrors to `rim+@1`
        assert_eq!(x.turned().tag(Dir::Up), Some(&tag("rim-@0")));
        assert_eq!(x.mirrored().tag(Dir::Up), Some(&tag("rim+@1")));
        assert_eq!(x.mirrored().tag(Dir::West), Some(&tag("edge-")));
        assert_eq!(x.mirrored().tag(Dir::East), None);
        assert_eq!(x.turned().tag(Dir::South), Some(&tag("edge+")));
        assert_eq!(x.mirrored().tag(Dir::Down), Some(&tag("cap@3")));
        // every code: four turns and two mirrors give it back
        for code in 0..=255u8 {
            assert_eq!(turn_code(turn_code(turn_code(turn_code(code)))), code);
            assert_eq!(mirror_code(mirror_code(code)), code);
            assert_eq!(
                turn_code(mirror_code(code)),
                mirror_code(turn_code(turn_code(turn_code(code))))
            );
        }
    }

    /// Faces are read the same way whatever the turn: turning the blocks moves each face's shape
    /// to the face the turn moves it to (and the mirror swaps each side pair).
    #[test]
    fn shapes_follow_their_faces() {
        let swap = |s: Shape| match s {
            Shape::Side(v) => Shape::Side((v & 0b0101) << 1 | (v & 0b1010) >> 1),
            Shape::Plan(v) => Shape::Plan(v),
        };
        let plan_mirror = |s: Shape| match s {
            Shape::Plan(v) => Shape::Plan(mirror_code(v)),
            side => side,
        };
        for code in 0..=255u8 {
            for d in Dir::ALL {
                let turned = Shape::of(turn_code(code), d.turned());
                if d.is_side() {
                    assert_eq!(turned, Shape::of(code, d));
                    assert_eq!(
                        Shape::of(mirror_code(code), d.mirrored()),
                        swap(Shape::of(code, d))
                    );
                } else {
                    assert_eq!(
                        turned,
                        Shape::Plan(turn_code(match Shape::of(code, d) {
                            Shape::Plan(v) => v,
                            _ => unreachable!(),
                        }))
                    );
                    assert_eq!(
                        Shape::of(mirror_code(code), d),
                        plan_mirror(Shape::of(code, d))
                    );
                }
            }
        }
    }

    /// Two faces fit exactly when the blocks they share agree: the neighbour east has this
    /// node's east column as its west column, the one above has this high slab as its low one.
    #[test]
    fn shapes_mate_when_the_shared_blocks_agree() {
        let at = |code: u8, slab: usize, p: usize| code >> (slab * 4 + p) & 1;
        for a in 0..=255u8 {
            for b in 0..=255u8 {
                let shared = |pairs: [(usize, usize); 2]| {
                    (0..2).all(|s| pairs.iter().all(|&(pa, pb)| at(a, s, pa) == at(b, s, pb)))
                };
                let want = [
                    shared([(NW, SW), (NE, SE)]), // b north of a
                    shared([(NE, NW), (SE, SW)]), // b east
                    shared([(SW, NW), (SE, NE)]), // b south
                    shared([(NW, NE), (SW, SE)]), // b west
                    (a >> 4) == (b & 0xf),        // b above
                    (a & 0xf) == (b >> 4),        // b below
                ];
                for d in Dir::ALL {
                    let fit = Shape::of(a, d).mates(Shape::of(b, d.opposite()));
                    assert_eq!(fit, want[d.index()], "{a:08b} {} {b:08b}", d.name());
                }
            }
        }
        assert!(
            Shape::Side(0b0001).mates(Shape::Side(0b0010)),
            "10.00 meets 01.00"
        );
        assert!(
            Shape::Side(0b1011).mates(Shape::Side(0b0111)),
            "11.01 meets 11.10"
        );
        assert!(!Shape::Side(0b0001).mates(Shape::Side(0b0001)));
        assert!(!Shape::Side(0).mates(Shape::Plan(0)));
    }

    #[test]
    fn the_worked_example_has_the_designs_faces() {
        let corner = Tuple::of(&module(CORNER)).unwrap();
        let run = Tuple::of(&module(RUN)).unwrap();
        // the table of section 6: north, east, south, west, up, down
        assert_eq!(
            faces(&corner),
            ["s:00.00", "s:10.00", "s:01.00", "s:00.00", "p:0000", "p:0001"]
        );
        assert_eq!(
            faces(&run),
            ["s:00.00", "s:10.00", "s:11.00", "s:01.00", "p:0000", "p:0011"]
        );
        assert_eq!(corner.tag(Dir::East), Some(&tag("stone")));
        assert_eq!(run.tag(Dir::West), Some(&tag("stone")));
        // the corner's east face meets the run's west face, shapes and tags
        assert!(corner.shape(Dir::East).mates(run.shape(Dir::West)));
        assert!(corner.mates(Dir::East, &run) && run.mates(Dir::West, &corner));
        // and its south face the run turned three times
        let run3 = run.variant(3, false);
        assert_eq!(run3.shape(Dir::North).to_string(), "s:10.00");
        assert!(corner.mates(Dir::South, &run3) && run3.mates(Dir::North, &corner));
        // a brick east face doesn't meet the stone west one, though the shapes fit
        let brick = Tuple {
            tags: [
                None,
                Some(tag("brick")),
                Some(tag("stone")),
                None,
                None,
                None,
            ],
            ..corner.clone()
        };
        assert!(!brick.mates(Dir::East, &run));

        // the turns of the contract's table (finding 27): blocks, tags, sides and down
        let row = |t: &Tuple| {
            let (low, high) = occupancy_strings(t.occupancy);
            let tagged: Vec<&str> = Dir::ALL
                .iter()
                .filter(|&&d| t.tag(d).is_some())
                .map(|d| d.name())
                .collect();
            let sides: Vec<String> = Dir::ALL[..4]
                .iter()
                .map(|&d| t.shape(d).to_string()[2..].to_string())
                .collect();
            format!(
                "{low}/{high} {} {} {}",
                tagged.join(","),
                sides.join(" "),
                t.shape(Dir::Down)
            )
        };
        let turns = |x: &Tuple| {
            (0..4)
                .map(|t| row(&x.variant(t, false)))
                .collect::<Vec<_>>()
        };
        assert_eq!(
            turns(&corner),
            [
                "0001/0000 east,south 00.00 10.00 01.00 00.00 p:0001",
                "0010/0000 south,west 00.00 00.00 10.00 01.00 p:0010",
                "1000/0000 north,west 01.00 00.00 00.00 10.00 p:1000",
                "0100/0000 north,east 10.00 01.00 00.00 00.00 p:0100",
            ]
        );
        assert_eq!(
            turns(&run),
            [
                "0011/0000 east,west 00.00 10.00 11.00 01.00 p:0011",
                "1010/0000 north,south 01.00 00.00 10.00 11.00 p:1010",
                "1100/0000 east,west 11.00 01.00 00.00 10.00 p:1100",
                "0101/0000 north,south 10.00 11.00 01.00 00.00 p:0101",
            ]
        );
        // every mirror is a turn already: the corner's is its first turn, the run's itself
        assert_eq!(corner.mirrored(), corner.variant(1, false));
        assert_eq!(run.mirrored(), run);
    }

    /// Brute force over the 256 codes: 70 classes under the turns, 55 with the mirror too.
    #[test]
    fn occupancy_has_70_classes_by_turns_and_55_with_mirrors() {
        let count = |mirror: bool| {
            (0..=255u8)
                .map(|c| class_key(c, mirror))
                .collect::<std::collections::BTreeSet<_>>()
                .len()
        };
        assert_eq!(count(false), 70);
        assert_eq!(count(true), 55);
        for mirror in [false, true] {
            // nothing filled and everything filled are classes of one code
            assert_eq!(
                (0..=255u8).filter(|&c| class_key(c, mirror) == 0).count(),
                1
            );
            assert_eq!(
                (0..=255u8)
                    .filter(|&c| class_key(c, mirror) == class_key(0xff, mirror))
                    .count(),
                1
            );
            // a class's key is its own code and the same from any of its codes
            for c in 0..=255u8 {
                let k = class_key(c, mirror);
                assert_eq!(class_key(k, mirror), k);
                assert_eq!(class_key(turn_code(c), mirror), k);
            }
        }
        // the corner and its mirror are one class either way (its mirror is a turn of it)
        let corner = 0b0000_1000;
        assert_eq!(
            class_key(corner, false),
            class_key(mirror_code(corner), false)
        );
        // three blocks low and one high beside the gap isn't a turn of its own mirror
        let chiral = 0b0001_1011; // low `1101`, high `1000`
        assert_ne!(
            class_key(chiral, false),
            class_key(mirror_code(chiral), false)
        );
        assert_eq!(
            class_key(chiral, true),
            class_key(mirror_code(chiral), true)
        );
    }

    #[test]
    fn occupancy_strings_read_and_print_back() {
        let m = |low: &str, high: &str| Module {
            occupancy: Some(Occupancy {
                low: low.into(),
                high: high.into(),
            }),
            ..Default::default()
        };
        assert_eq!(occupancy_code(&m("0001", "0000")), Some(0b0000_1000));
        assert_eq!(occupancy_code(&m("1000", "0110")), Some(0b0110_0001));
        assert_eq!(occupancy_code(&m("100", "0110")), None);
        for code in 0..=255u8 {
            let (low, high) = occupancy_strings(code);
            assert_eq!(occupancy_code(&m(&low, &high)), Some(code));
        }
    }
}
