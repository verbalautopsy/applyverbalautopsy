//! Random streams: the scheme AVA uses for every simulation, including its InSilicoVA, with the
//! metric set's own prefix.
//!
//! - The generator is ChaCha20 (Bernstein 2008) in its original layout: a 64-bit block counter
//!   and a 64-bit nonce, with output words read little-endian. This is the layout of
//!   `rand_chacha`'s `ChaCha20Rng` with `set_stream` and `set_word_pos`.
//! - The key is the SHA-256 hash of [`KEY_PREFIX`], the seed (u64, little-endian) and the split
//!   (u32, little-endian). Version 2's realistic draws have keys of their own
//!   ([`StreamKey::realistic`]), made from [`KEY_PREFIX_REALISTIC`], the seed, the split and κ,
//!   so version 1's streams are unchanged.
//! - The address is (scale, purpose, draw). The nonce is `(scale << 8) | purpose`, where the
//!   scale is the number of deaths, or 0 for the whole population. The stream starts at word
//!   position `draw × 2³²`, so every simulated population owns its own 2³² words, and a draw is
//!   the same however the draws are batched, threaded or ordered.
//! - Two words make a u64, low word first, and a uniform is `((x >> 11) + 0.5) × 2⁻⁵³`, never 0
//!   or 1. Where 32 bits are enough (choosing a cause, and a death within it, for each simulated
//!   death), one word is used: a uniform `(w + 0.5) × 2⁻³²`, or a position by Lemire's method.
//!
//! Methods scored with the same seed and split therefore see the same populations.

use rand_chacha::ChaCha20Rng;
use rand_chacha::rand_core::{RngCore, SeedableRng};
use sha2::{Digest, Sha256};

use super::error::{Result, value_error};

/// The prefix of every key: the metric set's ID, so these streams never coincide with a
/// method's.
pub const KEY_PREFIX: &[u8] = b"ava-metrics/1";

/// The prefix of version 2's realistic keys.
pub const KEY_PREFIX_REALISTIC: &[u8] = b"ava-metrics/2";

/// The largest scale an address can carry: `(scale << 8) | purpose` must fit in 64 bits.
pub const MAX_SCALE: u64 = (1 << 56) - 1;

/// The largest draw an address can carry: `draw × 2³²` words must fit in ChaCha20's 68-bit word
/// position.
pub const MAX_DRAW: u64 = (1 << 36) - 1;

/// What a stream's numbers are for: part of each stream's nonce.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum Purpose {
    /// Joint gain at a scale of m deaths, and the whole population of a per-death method.
    JointGain = 1,
    /// The legacy CSMF accuracy's resampled populations.
    Legacy = 2,
    /// The whole population of a joint method (the test split resampled at its own size).
    JointWhole = 3,
    /// The relative-error gain's drawn CSMFs.
    Relative = 4,
    /// The design's chance level of CSMF accuracy.
    Chance = 5,
    /// The posterior draws of the probability of dominance.
    Dominance = 6,
}

/// The key of one evaluation: a seed and a split.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct StreamKey([u8; 32]);

impl StreamKey {
    /// SHA-256(`KEY_PREFIX` ‖ seed as u64 LE ‖ split as u32 LE).
    pub fn new(seed: u64, split: u32) -> Self {
        let mut h = Sha256::new();
        h.update(KEY_PREFIX);
        h.update(seed.to_le_bytes());
        h.update(split.to_le_bytes());
        StreamKey(h.finalize().into())
    }

    /// Version 2's realistic draws at concentration κ: SHA-256(`KEY_PREFIX_REALISTIC` ‖ seed as
    /// u64 LE ‖ split as u32 LE ‖ κ's bits as u64 LE). Each κ has its own streams, and π₀ is not
    /// part of the key.
    pub fn realistic(seed: u64, split: u32, kappa: f64) -> Self {
        let mut h = Sha256::new();
        h.update(KEY_PREFIX_REALISTIC);
        h.update(seed.to_le_bytes());
        h.update(split.to_le_bytes());
        h.update(kappa.to_bits().to_le_bytes());
        StreamKey(h.finalize().into())
    }

    /// The stream for one draw at one scale, for one purpose.
    pub fn stream(&self, scale: u64, purpose: Purpose, draw: u64) -> Result<Stream> {
        if scale > MAX_SCALE {
            return Err(value_error(
                format!("scale {scale}"),
                format!("must be at most {MAX_SCALE}"),
            ));
        }
        if draw > MAX_DRAW {
            return Err(value_error(
                format!("draw {draw}"),
                format!("must be at most {MAX_DRAW}"),
            ));
        }
        let mut rng = ChaCha20Rng::from_seed(self.0);
        rng.set_stream((scale << 8) | purpose as u64);
        rng.set_word_pos(u128::from(draw) << 32);
        Ok(Stream { rng })
    }
}

/// A random stream positioned at one address.
#[derive(Debug, Clone)]
pub struct Stream {
    rng: ChaCha20Rng,
}

impl Stream {
    /// The next u64, from two words. The first word read is the low half.
    pub fn next_u64(&mut self) -> u64 {
        let lo = u64::from(self.rng.next_u32());
        let hi = u64::from(self.rng.next_u32());
        lo | (hi << 32)
    }

    /// The next uniform in (0, 1).
    pub fn uniform(&mut self) -> f64 {
        uniform_from_u64(self.next_u64())
    }

    /// The next word.
    pub fn next_u32(&mut self) -> u32 {
        self.rng.next_u32()
    }

    /// The next uniform in (0, 1) from one word: 32 bits of resolution, for choices among
    /// categories (each category's chance is right to within 2⁻³²).
    pub fn uniform32(&mut self) -> f64 {
        uniform_from_u32(self.next_u32())
    }
}

/// `(w + 0.5) × 2⁻³²`: exact in doubles, never 0 or 1.
pub fn uniform_from_u32(w: u32) -> f64 {
    (f64::from(w) + 0.5) * (1.0 / 4_294_967_296.0)
}

/// `((x >> 11) + 0.5) × 2⁻⁵³`. For `x >> 11 = 2⁵³ − 1` that sum rounds to 2⁵³ in doubles, which
/// would give exactly 1, so the largest double below 1 is returned instead. AVA's rewrite of
/// InSilicoVA makes the same correction to this formula.
pub fn uniform_from_u64(x: u64) -> f64 {
    const TWO_POW_M53: f64 = 1.0 / 9_007_199_254_740_992.0;
    let k = x >> 11;
    if k == (1 << 53) - 1 {
        return 1.0 - TWO_POW_M53;
    }
    (k as f64 + 0.5) * TWO_POW_M53
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn same_address_same_numbers() {
        let key = StreamKey::new(20261212, 3);
        let mut a = key.stream(100, Purpose::JointGain, 7).unwrap();
        let mut b = key.stream(100, Purpose::JointGain, 7).unwrap();
        for _ in 0..100 {
            assert_eq!(a.next_u64(), b.next_u64());
        }
    }

    #[test]
    fn addresses_differ() {
        let key = StreamKey::new(1, 0);
        let first = |scale, purpose, draw| key.stream(scale, purpose, draw).unwrap().next_u64();
        let base = first(10, Purpose::JointGain, 0);
        assert_ne!(base, first(100, Purpose::JointGain, 0));
        assert_ne!(base, first(10, Purpose::Legacy, 0));
        assert_ne!(base, first(10, Purpose::JointGain, 1));
        assert_ne!(
            base,
            StreamKey::new(1, 1)
                .stream(10, Purpose::JointGain, 0)
                .unwrap()
                .next_u64()
        );
        assert_ne!(
            base,
            StreamKey::new(2, 0)
                .stream(10, Purpose::JointGain, 0)
                .unwrap()
                .next_u64()
        );
    }

    #[test]
    fn known_answer() {
        // ChaCha20 with an all-zero key, nonce 0, block 0 (RFC 7539's test vector 1 for the
        // original layout): the first output word is 0xade0b876.
        let mut rng = ChaCha20Rng::from_seed([0; 32]);
        assert_eq!(rng.next_u32(), 0xade0_b876);
        // The whole scheme (key, nonce, word position, u64 assembly), against an independent
        // implementation of ChaCha20 written from RFC 8439 for these known answers.
        type Address = (u64, u32, u64, Purpose, u64);
        let cases: [(Address, [u64; 3]); 3] = [
            (
                (0, 0, 0, Purpose::JointGain, 0),
                [
                    0xf2d1_2e11_f71d_d07c,
                    0xf0e8_786f_9cf8_1928,
                    0xba5d_cf98_eb0f_436c,
                ],
            ),
            (
                (20_261_212, 3, 100, Purpose::JointGain, 7),
                [
                    0xd52d_862c_8a25_afb2,
                    0x0268_aa32_0c5c_3749,
                    0xbbd9_063f_dded_0391,
                ],
            ),
            (
                (5, 0, 1962, Purpose::Legacy, 999),
                [
                    0x024b_b5f9_ed8b_7359,
                    0x0bd8_c677_dec1_507e,
                    0xfa5f_b6dd_ae65_3113,
                ],
            ),
        ];
        for ((seed, split, scale, purpose, draw), expected) in cases {
            let mut s = StreamKey::new(seed, split)
                .stream(scale, purpose, draw)
                .unwrap();
            for e in expected {
                assert_eq!(s.next_u64(), e);
            }
        }
    }

    #[test]
    fn realistic_keys() {
        // SHA-256 of the prefix, seed, split and κ's bits, computed independently (Python's
        // hashlib) for these known answers.
        let hex = |k: &StreamKey| k.0.iter().map(|b| format!("{b:02x}")).collect::<String>();
        assert_eq!(
            hex(&StreamKey::realistic(20_261_217, 2, 100.0)),
            "5e475da81699cfef504fbe47ad5fa88b33fce3ebcb6f5abce2b07c113be9afc9"
        );
        assert_eq!(
            hex(&StreamKey::realistic(1, 0, 30.0)),
            "ce447272a8bd616fd504e959449390896c2d39ed45ef41c7fbb00c84338b5a1d"
        );
        // Each κ has its own streams, and none is version 1's.
        assert_ne!(
            StreamKey::realistic(1, 0, 30.0),
            StreamKey::realistic(1, 0, 300.0)
        );
        assert_ne!(StreamKey::realistic(1, 0, 30.0), StreamKey::new(1, 0));
    }

    #[test]
    fn uniform_ends() {
        assert!(uniform_from_u64(0) > 0.0);
        assert!(uniform_from_u64(u64::MAX) < 1.0);
        assert_eq!(uniform_from_u64(0), 0.5 / 9_007_199_254_740_992.0);
        assert_eq!(uniform_from_u32(0), 0.5 / 4_294_967_296.0);
        assert_eq!(uniform_from_u32(u32::MAX), 1.0 - 0.5 / 4_294_967_296.0);
    }

    #[test]
    fn words_and_u64s_share_one_sequence() {
        // A u64 is two words, low first: the word interface reads the same stream.
        let key = StreamKey::new(9, 1);
        let mut a = key.stream(10, Purpose::JointGain, 3).unwrap();
        let mut b = key.stream(10, Purpose::JointGain, 3).unwrap();
        let x = a.next_u64();
        let (lo, hi) = (b.next_u32(), b.next_u32());
        assert_eq!(x, u64::from(lo) | (u64::from(hi) << 32));
    }

    #[test]
    fn out_of_range_addresses() {
        let key = StreamKey::new(0, 0);
        assert!(key.stream(MAX_SCALE + 1, Purpose::JointGain, 0).is_err());
        assert!(key.stream(0, Purpose::JointGain, MAX_DRAW + 1).is_err());
    }
}
