//! log2 in Q16 from a committed table, so the entropy is the same integer on every target.
//!
//! `FRAC[m] = round(65536 * log2(1 + m / 256))`, made once by `tools/wfc_log_table.py` (40-digit
//! decimals, rounded half up) and pasted here; `FRAC_HASH` is the FNV-1a hash (64 bits, each
//! value's four little-endian bytes) it printed. The tests below check both. No build script
//! and no math call at solve time.

/// The fractional part of log2, in 1/65536ths, for the 8 bits after the leading one.
#[rustfmt::skip]
pub const FRAC: [u32; 256] = [
    0, 369, 736, 1102, 1466, 1829, 2190, 2551, 2909, 3267, 3623, 3978, 4331, 4683, 5034, 5384,
    5732, 6079, 6425, 6769, 7112, 7454, 7795, 8134, 8473, 8810, 9146, 9480, 9814, 10146, 10477, 10807,
    11136, 11464, 11791, 12116, 12440, 12764, 13086, 13407, 13727, 14046, 14363, 14680, 14996, 15310, 15624, 15937,
    16248, 16559, 16868, 17177, 17484, 17791, 18096, 18401, 18704, 19007, 19308, 19609, 19909, 20207, 20505, 20802,
    21098, 21393, 21687, 21980, 22272, 22564, 22854, 23144, 23433, 23720, 24007, 24293, 24579, 24863, 25146, 25429,
    25711, 25992, 26272, 26551, 26830, 27108, 27384, 27660, 27936, 28210, 28484, 28757, 29029, 29300, 29571, 29840,
    30109, 30378, 30645, 30912, 31178, 31443, 31707, 31971, 32234, 32496, 32758, 33019, 33279, 33538, 33797, 34055,
    34312, 34569, 34825, 35080, 35334, 35588, 35841, 36094, 36346, 36597, 36847, 37097, 37346, 37595, 37842, 38090,
    38336, 38582, 38827, 39072, 39316, 39559, 39802, 40044, 40286, 40527, 40767, 41006, 41246, 41484, 41722, 41959,
    42196, 42432, 42667, 42902, 43137, 43370, 43603, 43836, 44068, 44300, 44530, 44761, 44990, 45220, 45448, 45676,
    45904, 46131, 46357, 46583, 46809, 47034, 47258, 47482, 47705, 47928, 48150, 48372, 48593, 48813, 49034, 49253,
    49472, 49691, 49909, 50127, 50344, 50560, 50776, 50992, 51207, 51422, 51636, 51850, 52063, 52276, 52488, 52700,
    52911, 53122, 53332, 53542, 53751, 53960, 54169, 54377, 54584, 54791, 54998, 55204, 55410, 55615, 55820, 56025,
    56229, 56432, 56635, 56838, 57040, 57242, 57443, 57644, 57845, 58045, 58245, 58444, 58643, 58841, 59039, 59237,
    59434, 59631, 59827, 60023, 60219, 60414, 60609, 60803, 60997, 61190, 61384, 61576, 61769, 61961, 62152, 62343,
    62534, 62725, 62915, 63104, 63294, 63483, 63671, 63859, 64047, 64234, 64421, 64608, 64794, 64980, 65166, 65351,
];

/// What `tools/wfc_log_table.py` printed for `FRAC`.
pub const FRAC_HASH: u64 = 0x045d_85ee_dfd5_d1b6;

/// log2(x) in Q16 (x at least 1; 0 gives 0): the leading one's place, then the next 8 bits
/// through `FRAC`, cut, not interpolated. Never decreasing, off by under 2^-7 of a bit.
pub fn log2_q16(x: u64) -> u32 {
    if x == 0 {
        return 0;
    }
    let k = 63 - x.leading_zeros();
    let m = if k >= 8 { (x >> (k - 8)) & 0xff } else { (x << (8 - k)) & 0xff };
    (k << 16) + FRAC[m as usize]
}

/// The entropy of a domain in Q16, `L(S) - T / S`, from its weight sum `S` (at least 1) and
/// `T = sum of w * L(w)`. Never below 0: each `w <= S`, so `T <= S * L(S)`.
pub fn entropy(s: u64, t: u64) -> u64 {
    log2_q16(s) as u64 - t / s
}

#[cfg(test)]
mod tests {
    // the only test code of the decision path allowed floats: it checks the table against them
    use super::*;
    use crate::wfc::Dice;

    fn fnv1a(values: &[u32]) -> u64 {
        let mut h = 0xcbf2_9ce4_8422_2325u64;
        for b in values.iter().flat_map(|v| v.to_le_bytes()) {
            h = (h ^ b as u64).wrapping_mul(0x0000_0100_0000_01b3);
        }
        h
    }

    #[test]
    fn the_table_is_the_one_committed() {
        assert_eq!(fnv1a(&FRAC), FRAC_HASH, "(a) the hash the generator printed");
        assert_eq!(FRAC[0], 0, "(b)");
        assert!(FRAC.windows(2).all(|w| w[0] < w[1]) && FRAC[255] < 65536, "(b) strictly increasing, under one");
        for (m, &f) in FRAC.iter().enumerate() {
            let exact = (65536.0 * (1.0 + m as f64 / 256.0).log2()).round() as i64;
            assert!((f as i64 - exact).abs() <= 1, "(c) FRAC[{m}] = {f}, f64 says {exact}");
        }
        assert_eq!((FRAC[128], FRAC[255]), (38336, 65351), "(d) by hand: 65536 log2(1.5) = 38336.1");
    }

    #[test]
    fn the_log_doubles_and_never_goes_down() {
        for j in 0..64 {
            assert_eq!(log2_q16(1 << j), j << 16, "(e) L(2^{j})");
        }
        let mut d = Dice::new(5);
        for _ in 0..2000 {
            let x = 256 + d.below(1 << 30);
            let top = x.leading_zeros() - 1;
            for j in [1, 7, top] {
                assert_eq!(log2_q16(x << j), log2_q16(x) + (j << 16), "(e) L({x} * 2^{j})");
            }
        }
        assert!((1..70_000u64).all(|x| log2_q16(x) <= log2_q16(x + 1)), "(f)");
        for _ in 0..2000 {
            let x = d.next_u64() >> d.below(60);
            assert!(log2_q16(x) <= log2_q16(x.saturating_add(1)), "(f) at {x}");
            let e = (65536.0 * (x.max(1) as f64).log2()) as i64;
            assert!((log2_q16(x.max(1)) as i64 - e).abs() <= 600, "within 2^-7 bit at {x}");
        }
    }

    #[test]
    fn entropy_is_never_below_zero_and_exact_on_powers_of_two() {
        let mut d = Dice::new(11);
        for _ in 0..500 {
            let n = 1 + d.below(64);
            let w: Vec<u64> = (0..n).map(|_| 1 + d.below(55_049_400)).collect();
            let s: u64 = w.iter().sum();
            let t: u64 = w.iter().map(|&w| w * log2_q16(w) as u64).sum();
            let h = entropy(s, t);
            assert!(h <= log2_q16(s) as u64, "(g)");
            assert_eq!(h as u128, log2_q16(s) as u128 - t as u128 / s as u128);
        }
        assert_eq!(entropy(300, 300 * log2_q16(300) as u64), 0, "one variant");
        assert_eq!(entropy(4096 * 1000, 4096 * 1000 * log2_q16(1000) as u64), 12 << 16, "4,096 equal weights");
    }
}
