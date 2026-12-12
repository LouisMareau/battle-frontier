//! What may stand next to what: per direction and variant, the bitset of variants allowed
//! at the other end of an edge.

use super::{bits, BuildError, Dir, Variant, MAX_VARIANTS};

/// The tables, flat: `allowed(dir, m)` is the `W` words at `(dir * M + m) * W`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Compat {
    variants: u32,
    dirs: u8,
    words: usize,
    table: Vec<u64>,
}

impl Compat {
    /// Tables for `variants` (1 to `MAX_VARIANTS`) and `dirs` directions, nothing allowed yet.
    pub fn builder(variants: u32, dirs: u8) -> CompatBuilder {
        let error = if variants == 0 {
            Some(BuildError::NoVariants)
        } else if variants > MAX_VARIANTS {
            Some(BuildError::Variants(variants))
        } else {
            None
        };
        let words = bits::words(variants);
        let len = if error.is_some() { 0 } else { dirs as usize * variants as usize * words };
        CompatBuilder { compat: Compat { variants, dirs, words, table: vec![0; len] }, error }
    }

    pub fn variants(&self) -> u32 {
        self.variants
    }

    pub fn dirs(&self) -> u8 {
        self.dirs
    }

    pub fn words(&self) -> usize {
        self.words
    }

    /// The variants the other end of an edge through `dir` may be, given `m` at this end.
    pub fn allowed(&self, dir: Dir, m: Variant) -> &[u64] {
        let at = (dir as usize * self.variants as usize + m as usize) * self.words;
        &self.table[at..at + self.words]
    }
}

/// Bits set in any order make the same tables.
pub struct CompatBuilder {
    compat: Compat,
    error: Option<BuildError>,
}

impl CompatBuilder {
    /// `other` may be at the far end of an edge through `dir` from `m`.
    pub fn allow(&mut self, dir: Dir, m: Variant, other: Variant) -> &mut Self {
        if self.error.is_some() {
            return self;
        }
        let c = &mut self.compat;
        if dir >= c.dirs {
            self.error = Some(BuildError::Dir(dir));
        } else if m >= c.variants || other >= c.variants {
            self.error = Some(BuildError::Variant(m.max(other)));
        } else {
            let at = (dir as usize * c.variants as usize + m as usize) * c.words;
            bits::insert(&mut c.table[at..at + c.words], other);
        }
        self
    }

    pub fn allow_row(&mut self, dir: Dir, m: Variant, others: &[Variant]) -> &mut Self {
        for &o in others {
            self.allow(dir, m, o);
        }
        self
    }

    pub fn build(&mut self) -> Result<Compat, BuildError> {
        match self.error.take() {
            Some(e) => Err(e),
            None => Ok(std::mem::replace(&mut self.compat, Compat { variants: 0, dirs: 0, words: 1, table: vec![] })),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tables_do_not_depend_on_the_order_they_are_filled_in() {
        let a = Compat::builder(70, 2).allow(0, 1, 69).allow_row(1, 69, &[0, 64, 3]).build().unwrap();
        let b = Compat::builder(70, 2).allow_row(1, 69, &[64, 3, 0, 3]).allow(0, 1, 69).build().unwrap();
        assert_eq!(a, b);
        assert_eq!(bits::ones(a.allowed(1, 69)).collect::<Vec<_>>(), vec![0, 3, 64]);
        assert_eq!(bits::ones(a.allowed(0, 1)).collect::<Vec<_>>(), vec![69]);
        assert_eq!(bits::count(a.allowed(0, 0)), 0);
        assert_eq!(Compat::builder(0, 1).build(), Err(BuildError::NoVariants));
        assert_eq!(Compat::builder(4097, 1).build(), Err(BuildError::Variants(4097)));
        assert_eq!(Compat::builder(3, 1).allow(1, 0, 0).build(), Err(BuildError::Dir(1)));
        assert_eq!(Compat::builder(3, 1).allow(0, 0, 3).build(), Err(BuildError::Variant(3)));
    }
}
