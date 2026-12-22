//! Deterministic random numbers and value noise.
//!
//! Ported from the mockup (`mulberry32`, `hash1`, `hashStr`, `vnoise`) so that a project produces
//! the same distribution of splines as in the reference. Everything here depends only on its
//! arguments; there is no global state and no system randomness.

/// JavaScript `ToInt32`: wraps a number into the signed 32 bit range.
///
/// The mockup seeds its generators with `(expr)|0`; seeds above 2^31 wrap around instead of
/// saturating, which is what this function reproduces.
pub fn to_int32(x: f64) -> i32 {
    if !x.is_finite() {
        return 0;
    }
    // rem_euclid keeps the value exact: both operands are integers below 2^53.
    let m = x.trunc().rem_euclid(4_294_967_296.0);
    (m as u64 as u32) as i32
}

/// The `mulberry32` generator of the mockup. Yields numbers in `[0, 1)`.
#[derive(Debug, Clone)]
pub struct Mulberry32 {
    a: u32,
}

impl Mulberry32 {
    pub fn new(seed: i32) -> Self {
        Self { a: seed as u32 }
    }

    /// Seeds from a JavaScript-style number expression (`expr|0`).
    pub fn from_f64(seed: f64) -> Self {
        Self::new(to_int32(seed))
    }

    pub fn next_f64(&mut self) -> f64 {
        self.a = self.a.wrapping_add(0x6D2B_79F5);
        let a = self.a;
        let mut t = (a ^ (a >> 15)).wrapping_mul(1 | a);
        t = t.wrapping_add((t ^ (t >> 7)).wrapping_mul(61 | t)) ^ t;
        f64::from(t ^ (t >> 14)) / 4_294_967_296.0
    }
}

/// Classic sine hash, `[0, 1)`.
///
/// `sin` comes from the platform maths library, so the last bits can differ between machines.
/// The factor 43758 amplifies that to about 1e-11, far below anything visible.
pub fn hash1(x: f64) -> f64 {
    let s = (x * 127.1 + 11.7).sin() * 43758.5453;
    s - s.floor()
}

/// String hash of the mockup (`h = h*31 + charCode`, 32 bit, absolute value).
///
/// Works on UTF-16 code units like JavaScript, so ids with non-ASCII characters hash the same.
pub fn hash_str(s: &str) -> u32 {
    let mut h: i32 = 0;
    for unit in s.encode_utf16() {
        h = h.wrapping_mul(31).wrapping_add(i32::from(unit));
    }
    h.unsigned_abs()
}

/// 1D value noise with smoothstep interpolation, `[0, 1)`.
pub fn vnoise(x: f64) -> f64 {
    let i = x.floor();
    let f = x - i;
    let u = f * f * (3.0 - 2.0 * f);
    hash1(i) * (1.0 - u) + hash1(i + 1.0) * u
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mulberry_matches_reference_values() {
        // Values produced by the JavaScript reference: mulberry32(17), first three numbers.
        let mut r = Mulberry32::new(17);
        let got = [r.next_f64(), r.next_f64(), r.next_f64()];
        let want = [
            0.677_150_296_047_329_9,
            0.192_656_921_222_805_98,
            0.531_383_906_491_100_8,
        ];
        for (g, w) in got.iter().zip(want) {
            assert!((g - w).abs() < 1e-15, "{g} != {w}");
        }
    }

    #[test]
    fn mulberry_is_in_unit_range_and_repeatable() {
        let mut a = Mulberry32::new(-5);
        let mut b = Mulberry32::new(-5);
        for _ in 0..1000 {
            let x = a.next_f64();
            assert!((0.0..1.0).contains(&x));
            assert_eq!(x, b.next_f64());
        }
    }

    #[test]
    fn to_int32_wraps_like_javascript() {
        assert_eq!(to_int32(0.0), 0);
        assert_eq!(to_int32(2_147_483_648.0), -2_147_483_648);
        assert_eq!(to_int32(4_294_967_296.0), 0);
        assert_eq!(to_int32(-1.0), -1);
        assert_eq!(to_int32(4_294_967_297.5), 1);
        assert_eq!(to_int32(f64::NAN), 0);
    }

    #[test]
    fn hash_str_matches_reference() {
        assert_eq!(hash_str(""), 0);
        assert_eq!(hash_str("n3"), 110 * 31 + 51);
        assert_eq!(hash_str("n24"), (110 * 31 + 50) * 31 + 52);
    }

    #[test]
    fn noise_is_continuous_at_integers() {
        for i in 0..20 {
            let x = f64::from(i);
            assert!((vnoise(x) - hash1(x)).abs() < 1e-12);
            assert!((vnoise(x - 1e-9) - vnoise(x + 1e-9)).abs() < 1e-6);
        }
    }
}
