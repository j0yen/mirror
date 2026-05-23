//! Deterministic seeded RNG (small xorshift). AC4 requires byte-identical
//! sampling outputs from a given `--seed`; the std library does not ship a
//! deterministic seedable RNG, so we keep a tiny one in-crate to avoid
//! pulling in `rand`.

#![allow(
    clippy::as_conversions,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::missing_const_for_fn,
    clippy::too_long_first_doc_paragraph
)]

/// xorshift64* deterministic PRNG.
#[derive(Debug, Clone)]
pub struct Rng {
    state: u64,
}

impl Rng {
    /// Construct from a seed. Seed 0 is replaced with a constant so the
    /// generator never degenerates.
    #[must_use]
    pub const fn new(seed: u64) -> Self {
        let state = if seed == 0 { 0x9E37_79B9_7F4A_7C15 } else { seed };
        Self { state }
    }

    /// Produce the next u64 in the stream.
    pub fn next_u64(&mut self) -> u64 {
        let mut x = self.state;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.state = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    /// Produce an integer in [0, n). Returns 0 if n == 0.
    pub fn gen_range(&mut self, n: usize) -> usize {
        if n == 0 {
            return 0;
        }
        // Truncated modulo bias is acceptable here — sampling is small.
        let r = self.next_u64();
        #[allow(clippy::cast_possible_truncation)]
        let m = (r as usize) % n;
        m
    }

    /// In-place Fisher-Yates shuffle, deterministic given construction seed.
    pub fn shuffle<T>(&mut self, slice: &mut [T]) {
        let n = slice.len();
        if n < 2 {
            return;
        }
        let mut i = n - 1;
        while i > 0 {
            let j = self.gen_range(i + 1);
            slice.swap(i, j);
            i -= 1;
        }
    }
}

#[cfg(test)]
#[allow(clippy::expect_used, clippy::unwrap_used, clippy::indexing_slicing, clippy::panic)]
mod tests {
    use super::*;

    #[test]
    fn deterministic_sequence() {
        let mut a = Rng::new(42);
        let mut b = Rng::new(42);
        for _ in 0..16 {
            assert_eq!(a.next_u64(), b.next_u64());
        }
    }

    #[test]
    fn shuffle_is_seeded() {
        let mut v1: Vec<u32> = (0..10).collect();
        let mut v2: Vec<u32> = (0..10).collect();
        Rng::new(7).shuffle(&mut v1);
        Rng::new(7).shuffle(&mut v2);
        assert_eq!(v1, v2);
    }
}
