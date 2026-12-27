//! Random numbers by address. A number is a function of the seed, the iteration, what it is for
//! and an index (a death, a cause, a level), so any thread can draw it at any time and get the
//! same one.
//!
//! The generator is ChaCha20 in its original layout: the key holds the seed, the nonce the
//! iteration and the purpose, and the block counter starts at the index.

/// What a random number is for.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u8)]
pub enum Purpose {
    /// The probability of a grade; index: the level.
    Level = 1,
    /// A death's cause; index: the death.
    Cause = 2,
    /// The mean and the variance of the causes' effects.
    Spread = 3,
    /// A cause's share; index: the cause.
    Share = 4,
    /// A death's weight in the shares of its group; index: the death.
    Weight = 5,
}

/// The key of a run.
#[derive(Clone, Copy, Debug)]
pub struct Seed([u32; 8]);

impl Seed {
    pub fn new(seed: u64) -> Self {
        let mut key = [0; 8];
        // "AVA InSilicoVA 1", so that no other use of the generator shares its numbers.
        for (k, b) in key[2..6].iter_mut().zip(b"AVA InSilicoVA 1".as_chunks().0) {
            *k = u32::from_le_bytes(*b);
        }
        (key[0], key[1]) = (seed as u32, (seed >> 32) as u32);
        Self(key)
    }

    /// The numbers at an address. Indices are below 2³⁶ and iterations below 2⁵⁶.
    pub fn at(&self, iteration: u64, purpose: Purpose, index: u64) -> Stream {
        Stream {
            key: self.0,
            nonce: (iteration << 8) | purpose as u64,
            block: index << 28,
            words: [0; 16],
            used: 16,
        }
    }
}

/// The numbers at one address, as many as are wanted.
#[derive(Clone, Debug)]
pub struct Stream {
    key: [u32; 8],
    nonce: u64,
    block: u64,
    words: [u32; 16],
    used: usize,
}

impl Stream {
    fn word(&mut self) -> u32 {
        if self.used == 16 {
            self.words = block(&self.key, self.block, self.nonce);
            self.block = self.block.wrapping_add(1);
            self.used = 0;
        }
        self.used += 1;
        self.words[self.used - 1]
    }

    /// Uniform in (0, 1), never 0 or 1.
    pub fn uniform(&mut self) -> f64 {
        let x = u64::from(self.word()) | (u64::from(self.word()) << 32);
        // The largest of the 2⁵³ values would round to 1.
        let k = (x >> 11).min((1 << 53) - 2);
        (k as f64 + 0.5) / (1_u64 << 53) as f64
    }
}

/// ChaCha20's block function.
fn block(key: &[u32; 8], counter: u64, nonce: u64) -> [u32; 16] {
    let mut start = [0; 16];
    start[..4].copy_from_slice(&[0x6170_7865, 0x3320_646e, 0x7962_2d32, 0x6b20_6574]);
    start[4..12].copy_from_slice(key);
    start[12..].copy_from_slice(&[
        counter as u32,
        (counter >> 32) as u32,
        nonce as u32,
        (nonce >> 32) as u32,
    ]);
    let mut x = start;
    let mut quarter = |a: usize, b: usize, c: usize, d: usize| {
        x[a] = x[a].wrapping_add(x[b]);
        x[d] = (x[d] ^ x[a]).rotate_left(16);
        x[c] = x[c].wrapping_add(x[d]);
        x[b] = (x[b] ^ x[c]).rotate_left(12);
        x[a] = x[a].wrapping_add(x[b]);
        x[d] = (x[d] ^ x[a]).rotate_left(8);
        x[c] = x[c].wrapping_add(x[d]);
        x[b] = (x[b] ^ x[c]).rotate_left(7);
    };
    for _ in 0..10 {
        quarter(0, 4, 8, 12);
        quarter(1, 5, 9, 13);
        quarter(2, 6, 10, 14);
        quarter(3, 7, 11, 15);
        quarter(0, 5, 10, 15);
        quarter(1, 6, 11, 12);
        quarter(2, 7, 8, 13);
        quarter(3, 4, 9, 14);
    }
    std::array::from_fn(|i| x[i].wrapping_add(start[i]))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RFC 8439, section 2.3.2. Its nonce of three words is the counter's high word and ours.
    #[test]
    fn the_block_function_is_chacha20s() {
        let key: [u32; 8] = std::array::from_fn(|i| {
            let b = 4 * i as u32;
            b | (b + 1) << 8 | (b + 2) << 16 | (b + 3) << 24
        });
        let counter = 1 | 0x0900_0000_u64 << 32;
        let words = block(&key, counter, 0x4a00_0000);
        let want: [u32; 16] = [
            0xe4e7_f110,
            0x1559_3bd1,
            0x1fdd_0f50,
            0xc471_20a3,
            0xc7f4_d1c7,
            0x0368_c033,
            0x9aaa_2204,
            0x4e6c_d4c3,
            0x4664_82d2,
            0x09aa_9f07,
            0x05d7_c214,
            0xa202_8bd9,
            0xd19c_12b5,
            0xb94e_16de,
            0xe883_d0cb,
            0x4e3c_50a2,
        ];
        assert_eq!(words, want);
    }

    #[test]
    fn an_address_always_gives_the_same_numbers() {
        let draw = |seed, t, p, i| Seed::new(seed).at(t, p, i).uniform();
        let first = draw(1, 5, Purpose::Cause, 9);
        assert_eq!(first, draw(1, 5, Purpose::Cause, 9));
        for other in [
            draw(2, 5, Purpose::Cause, 9),
            draw(1, 6, Purpose::Cause, 9),
            draw(1, 5, Purpose::Level, 9),
            draw(1, 5, Purpose::Cause, 10),
        ] {
            assert_ne!(first, other);
        }
    }

    #[test]
    fn uniform_numbers_are_uniform() {
        let mut s = Seed::new(3).at(1, Purpose::Share, 0);
        let n = 100_000;
        let mut cells = [0; 20];
        for _ in 0..n {
            let u = s.uniform();
            assert!(u > 0.0 && u < 1.0);
            cells[(u * 20.0) as usize] += 1;
        }
        let expected = f64::from(n) / 20.0;
        let chi2: f64 = cells
            .iter()
            .map(|&c| (f64::from(c) - expected).powi(2) / expected)
            .sum();
        assert!(chi2 < 43.8, "{chi2}"); // 19 degrees of freedom, 1 in 1000
    }
}
