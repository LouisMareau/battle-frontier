//! Recipes: larger patterns of the volume layer, one file each under `data/recipes/`. A recipe
//! is a pattern of dual nodes, each with the blocks it must hold; where a map's blocks show the
//! pattern, the nodes of it that name a tag may only take a module carrying that tag on some
//! face (a chimney on a ridge's middle, a door at a wall's foot). It's applied before the solve,
//! as a narrowing of those nodes' choices, never as code: a recipe that would leave a node
//! nothing is passed over there.

use serde::{Deserialize, Serialize};

use crate::module::{Module, ModuleLayer, Occupancy, layer_variants};
use crate::socket::Tag;

/// How far from its first node a recipe's pattern may reach, in nodes each way.
pub const RECIPE_REACH: i32 = 4;

fn is_false(v: &bool) -> bool {
    !*v
}

/// One node of a recipe's pattern.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecipeNode {
    /// where it is from the pattern's origin, in nodes: east, south, up
    pub at: [i32; 3],
    /// the blocks it holds, as a module's
    pub occupancy: Occupancy,
    /// the tag forced on it (none: it must only match)
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub tag: String,
}

impl RecipeNode {
    /// Its blocks as one byte (bit `slab * 4 + place`), if the strings are right.
    pub fn code(&self) -> Option<u8> {
        let bits = self.occupancy.bits()?;
        Some(bits.iter().enumerate().fold(0, |code, (i, &b)| code | (u8::from(b) << i)))
    }
}

/// `data/recipes/<id>.json`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Recipe {
    pub id: String,
    pub layer: ModuleLayer,
    /// the pattern is looked for turned the three other ways too
    #[serde(default, skip_serializing_if = "is_false")]
    pub turns: bool,
    pub pattern: Vec<RecipeNode>,
}

impl Recipe {
    /// What's wrong with the record on its own, as the content check says it (without the
    /// `recipes/<id>: ` in front).
    pub fn problems(&self) -> Vec<String> {
        let mut out = vec![];
        if self.id.is_empty() || !self.id.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_') {
            out.push("its id must be lowercase letters, digits and _".to_string());
        }
        if self.layer != ModuleLayer::Volume {
            out.push(format!("on the {} layer: only volume recipes are applied so far", self.layer.name()));
        }
        if self.pattern.is_empty() {
            out.push("an empty pattern: it matches nothing".to_string());
        }
        if !self.pattern.is_empty() && self.pattern.iter().all(|n| n.tag.is_empty()) {
            out.push("no node of its pattern has a tag: it forces nothing".to_string());
        }
        for (i, n) in self.pattern.iter().enumerate() {
            let [x, z, y] = n.at;
            let at = format!("pattern [{x}, {z}, {y}]");
            if self.pattern[..i].iter().any(|m| m.at == n.at) {
                out.push(format!("{at}: twice"));
            }
            if n.at.iter().any(|d| d.abs() > RECIPE_REACH) {
                out.push(format!("{at}: more than {RECIPE_REACH} nodes from its origin"));
            }
            for (slab, s) in [("low", &n.occupancy.low), ("high", &n.occupancy.high)] {
                if s.len() != 4 || !s.chars().all(|c| c == '0' || c == '1') {
                    out.push(format!("{at}: occupancy {slab} \"{s}\": four of 0 and 1 (north-west, north-east, south-west, south-east)"));
                }
            }
            if n.tag.is_empty() {
                continue;
            }
            match Tag::parse(&n.tag) {
                Some(t) if t.sign.is_none() && t.rot.is_none() => {}
                _ => out.push(format!("{at}: tag \"{}\": a tag's name only (a-z, 0-9 and _ starting with a letter; no sign, no @k)", n.tag)),
            }
            if n.code() == Some(0) {
                out.push(format!("{at}: a tag on a node holding no block: nothing is laid there"));
            }
        }
        out
    }

    /// The tagged nodes of its pattern no module of its layer could take: no variant fills
    /// their blocks with that tag on a face, so the recipe never forces anything there. As the
    /// content check says it (without the `recipes/<id>: ` in front).
    pub fn kit_problems<'a>(&self, modules: impl IntoIterator<Item = &'a Module>) -> Vec<String> {
        let variants = layer_variants(modules, self.layer);
        let mut out = vec![];
        for n in self.pattern.iter().filter(|n| !n.tag.is_empty()) {
            let Some(code) = n.code().filter(|&c| c != 0) else { continue };
            let fits = variants.iter().any(|v| v.occupancy == code && v.faces.iter().flatten().any(|t| t.name == n.tag));
            if !fits {
                let [x, z, y] = n.at;
                out.push(format!(
                    "pattern [{x}, {z}, {y}]: no {} module fills low {}, high {} with the tag \"{}\" on a face: it's never forced",
                    self.layer.name(),
                    n.occupancy.low,
                    n.occupancy.high,
                    n.tag
                ));
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn node(at: [i32; 3], low: &str, high: &str, tag: &str) -> RecipeNode {
        RecipeNode { at, occupancy: Occupancy { low: low.into(), high: high.into() }, tag: tag.into() }
    }

    fn chimney() -> Recipe {
        Recipe {
            id: "chimney".into(),
            layer: ModuleLayer::Volume,
            turns: true,
            pattern: vec![node([0, 0, 0], "1111", "0000", "chimney"), node([1, 0, 0], "1111", "0000", ""), node([-1, 0, 0], "1111", "0000", "")],
        }
    }

    #[test]
    fn a_recipe_reads_and_writes_back_the_same() {
        let text = r#"{ "id": "chimney", "layer": "volume", "turns": true, "pattern": [
            { "at": [0, 0, 0], "occupancy": { "low": "1111", "high": "0000" }, "tag": "chimney" },
            { "at": [1, 0, 0], "occupancy": { "low": "1111", "high": "0000" } },
            { "at": [-1, 0, 0], "occupancy": { "low": "1111", "high": "0000" } } ] }"#;
        let r: Recipe = serde_json::from_str(text).unwrap();
        assert_eq!(r, chimney());
        let again: Recipe = serde_json::from_str(&crate::to_text(&r)).unwrap();
        assert_eq!(again, r);
        assert!(!crate::to_text(&r).contains("\"tag\": \"\""), "an untagged node writes no tag");
        assert_eq!(r.pattern[0].code(), Some(0b0000_1111));
        assert_eq!(r.problems(), Vec::<String>::new());
    }

    #[test]
    fn what_the_content_check_says_of_a_recipe() {
        let mut r = chimney();
        r.id = "Chimney".into();
        r.layer = ModuleLayer::Stroke;
        r.pattern.push(node([1, 0, 0], "11", "0000", "edge+"));
        r.pattern.push(node([5, 0, 0], "0000", "0000", "chimney"));
        assert_eq!(
            r.problems(),
            [
                "its id must be lowercase letters, digits and _",
                "on the stroke layer: only volume recipes are applied so far",
                "pattern [1, 0, 0]: twice",
                "pattern [1, 0, 0]: occupancy low \"11\": four of 0 and 1 (north-west, north-east, south-west, south-east)",
                "pattern [1, 0, 0]: tag \"edge+\": a tag's name only (a-z, 0-9 and _ starting with a letter; no sign, no @k)",
                "pattern [5, 0, 0]: more than 4 nodes from its origin",
                "pattern [5, 0, 0]: a tag on a node holding no block: nothing is laid there",
            ]
        );
        let bare = Recipe { pattern: vec![node([0, 0, 0], "1111", "0000", "")], ..chimney() };
        assert_eq!(bare.problems(), ["no node of its pattern has a tag: it forces nothing"]);
        assert_eq!(Recipe { pattern: vec![], ..chimney() }.problems(), ["an empty pattern: it matches nothing"]);
    }

    #[test]
    fn a_tag_no_module_carries_on_those_blocks_is_never_forced() {
        let module = |id: &str, low: &str, high: &str, tags: &[(&str, &str)]| Module {
            id: id.into(),
            mesh: format!("models/{id}.glb"),
            mirror: true,
            occupancy: Some(Occupancy { low: low.into(), high: high.into() }),
            tags: crate::Faces(tags.iter().map(|(f, t)| (f.to_string(), t.to_string())).collect()),
            ..Default::default()
        };
        // the chimney sits on a ridge (1111 low, nothing high), tagged up
        let kit = [module("ridge", "1111", "0000", &[]), module("chimney", "1111", "0000", &[("up", "chimney@0")])];
        assert_eq!(chimney().kit_problems(&kit), Vec::<String>::new());
        // on another code, or with another tag, nothing fits
        let other = [module("ridge", "1111", "0000", &[]), module("chimney", "0011", "0000", &[("up", "chimney@0")])];
        assert_eq!(chimney().kit_problems(&other), ["pattern [0, 0, 0]: no volume module fills low 1111, high 0000 with the tag \"chimney\" on a face: it's never forced"]);
        // a turned module counts: its variants fill the turned blocks
        let turned = [module("chimney", "0101", "0000", &[("east", "chimney")])];
        let wall = Recipe { pattern: vec![node([0, 0, 0], "0011", "0000", "chimney")], ..chimney() };
        assert_eq!(wall.kit_problems(&turned), Vec::<String>::new());
        // the content check says both (a record wrong on its own isn't checked against the kit)
        let mut c = crate::Content::default();
        for m in other {
            c.modules.put(m, crate::Space::Content);
        }
        c.recipes.put(chimney(), crate::Space::Content);
        c.recipes.put(Recipe { id: "Bad".into(), ..chimney() }, crate::Space::Content);
        let said: Vec<String> = c.validate().into_iter().filter(|p| p.starts_with("recipes/")).collect();
        assert_eq!(
            said,
            [
                "recipes/chimney: pattern [0, 0, 0]: no volume module fills low 1111, high 0000 with the tag \"chimney\" on a face: it's never forced",
                "recipes/Bad: its id must be lowercase letters, digits and _",
            ]
        );
    }
}
