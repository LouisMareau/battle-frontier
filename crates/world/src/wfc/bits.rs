//! Domains as bitsets: a domain is `words(m)` `u64` words, bit `v` for variant `v`, bits at
//! or above `m` always 0. No type of its own: a solve keeps every domain in one flat `Vec`.

use super::Variant;

/// How many words a domain of `m` variants takes (one at least).
pub fn words(m: u32) -> usize {
    (m as usize).div_ceil(64).max(1)
}

/// Every one of `m` variants.
pub fn full(m: u32) -> Vec<u64> {
    let mut out = vec![0; words(m)];
    for (i, w) in out.iter_mut().enumerate() {
        let left = (m as usize).saturating_sub(i * 64);
        *w = if left >= 64 { u64::MAX } else { (1u64 << left) - 1 };
    }
    out
}

/// The variants given, as a domain of `m`; any at or above `m` is left out.
pub fn mask(m: u32, variants: &[Variant]) -> Vec<u64> {
    let mut out = vec![0; words(m)];
    for &v in variants.iter().filter(|&&v| v < m) {
        insert(&mut out, v);
    }
    out
}

pub fn contains(b: &[u64], v: Variant) -> bool {
    b.get(v as usize / 64).is_some_and(|w| (w >> (v % 64)) & 1 == 1)
}

pub fn insert(b: &mut [u64], v: Variant) {
    b[v as usize / 64] |= 1 << (v % 64);
}

pub fn count(b: &[u64]) -> u32 {
    b.iter().map(|w| w.count_ones()).sum()
}

/// The variants in a domain, lowest first.
pub fn ones(b: &[u64]) -> impl Iterator<Item = Variant> + '_ {
    b.iter().enumerate().flat_map(|(i, &w)| Ones(w).map(move |k| i as u32 * 64 + k))
}

pub fn first_one(b: &[u64]) -> Option<Variant> {
    b.iter().enumerate().find(|(_, &w)| w != 0).map(|(i, w)| i as u32 * 64 + w.trailing_zeros())
}

/// `a` loses what `b` has.
pub fn and_not(a: &mut [u64], b: &[u64]) {
    for (x, y) in a.iter_mut().zip(b) {
        *x &= !y;
    }
}

pub fn is_subset(a: &[u64], b: &[u64]) -> bool {
    a.iter().zip(b).all(|(x, y)| x & !y == 0)
}

pub fn intersects(a: &[u64], b: &[u64]) -> bool {
    a.iter().zip(b).any(|(x, y)| x & y != 0)
}

/// The set bits of one word, lowest first.
pub(super) struct Ones(pub(super) u64);

impl Iterator for Ones {
    type Item = u32;

    fn next(&mut self) -> Option<u32> {
        if self.0 == 0 {
            return None;
        }
        let k = self.0.trailing_zeros();
        self.0 &= self.0 - 1;
        Some(k)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn domains_cross_the_word_boundary() {
        assert_eq!((words(0), words(1), words(64), words(65), words(4096)), (1, 1, 1, 2, 64));
        assert_eq!(full(65), vec![u64::MAX, 1]);
        assert_eq!(full(64), vec![u64::MAX]);
        assert_eq!(count(&full(130)), 130);
        let m = mask(130, &[129, 3, 64, 200]);
        assert_eq!(ones(&m).collect::<Vec<_>>(), vec![3, 64, 129], "lowest first, out of range left out");
        assert_eq!(first_one(&m), Some(3));
        assert!(contains(&m, 64) && !contains(&m, 65) && !contains(&m, 9999));
        let mut a = full(130);
        and_not(&mut a, &m);
        assert_eq!(count(&a), 127);
        assert!(!intersects(&a, &m) && is_subset(&m, &full(130)) && !is_subset(&full(130), &m));
        assert_eq!(first_one(&[0, 0]), None);
    }
}
