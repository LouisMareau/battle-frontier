//! The solver's one generator: splitmix64, all 64 bits, no float.

/// splitmix64 (the same state update as the floors' and railings' dice, but whole `u64`s).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Dice(u64);

const GOLDEN: u64 = 0x9e37_79b9_7f4a_7c15;

impl Dice {
    pub fn new(seed: u64) -> Dice {
        Dice(seed)
    }

    /// The dice of restart `k` of a solve (run 0 is the seed itself).
    pub fn run(seed: u64, k: u32) -> Dice {
        Dice(seed ^ (k as u64).wrapping_mul(GOLDEN))
    }

    pub fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(GOLDEN);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    /// A number in `0..n` (0 when `n` is 0), by the high half of a 128-bit product.
    pub fn below(&mut self, n: u64) -> u64 {
        ((self.next_u64() as u128 * n as u128) >> 64) as u64
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splitmix64_as_published() {
        // the reference outputs of splitmix64 seeded with 0
        let mut d = Dice::new(0);
        assert_eq!([d.next_u64(), d.next_u64(), d.next_u64()], [0xe220_a839_7b1d_cdaf, 0x6e78_9e6a_a1b9_65f4, 0x06c4_5d18_8009_454f]);
        assert_eq!(Dice::run(7, 0), Dice::new(7));
        assert_ne!(Dice::run(7, 1), Dice::new(7));
        let mut d = Dice::new(42);
        assert!((0..1000).all(|_| d.below(5) < 5));
        assert_eq!(d.below(0), 0);
        assert_eq!(Dice::new(9).below(1 << 40), ((Dice::new(9).next_u64() as u128 * (1u128 << 40)) >> 64) as u64);
    }
}
