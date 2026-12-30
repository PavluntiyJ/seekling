//! The number that stands for some bytes in what the program saves: the checksum of an index file, and the names of the
//! index files of folders and shares. Every saved index depends on it, so it must not change.

const SECRET: [u64; 4] = [0xa076_1d64_78bd_642f, 0xe703_7ed1_a0b4_28db, 0x8ebc_6af0_9c88_c6e3, 0x5899_65cc_7537_4cc3];

/// The low and high halves of the product, xored.
#[inline(always)]
fn wymix(a: u64, b: u64) -> u64 {
    let w = u128::from(a) * u128::from(b);
    w as u64 ^ (w >> 64) as u64
}

pub fn digest(b: &[u8], seed: u64) -> u64 {
    let mut acc = seed ^ wymix(seed ^ SECRET[0], SECRET[1]);
    let (words, rest) = b.as_chunks::<8>();
    for w in words {
        acc = wymix(u64::from_le_bytes(*w) ^ SECRET[1], acc);
    }
    acc ^= (b.len() as u64).wrapping_mul(SECRET[3]);
    if !rest.is_empty() {
        let mut tail = [0; 8];
        tail[..rest.len()].copy_from_slice(rest);
        acc = wymix(u64::from_le_bytes(tail) ^ SECRET[2], acc);
    }
    wymix(acc ^ SECRET[0], SECRET[1])
}

/// Scrambles a number so that every bit of it reaches every bit of the result (the end of MurmurHash3).
#[inline(always)]
pub(crate) fn mix64(x: u64) -> u64 {
    let a = (x ^ (x >> 33)).wrapping_mul(0xFF51_AFD7_ED55_8CCD);
    let b = (a ^ (a >> 33)).wrapping_mul(0xC4CE_B9FE_1A85_EC53);
    b ^ (b >> 33)
}

/// Hashes the numbers that maps in memory are keyed by. Nothing saved depends on it.
#[derive(Clone, Copy, Default)]
pub struct Mixer(u64);

impl std::hash::Hasher for Mixer {
    fn write(&mut self, b: &[u8]) {
        self.0 = digest(b, self.0);
    }
    fn write_u32(&mut self, x: u32) {
        self.0 = mix64(self.0 ^ u64::from(x));
    }
    fn write_u64(&mut self, x: u64) {
        self.0 = mix64(self.0 ^ x);
    }
    fn finish(&self) -> u64 {
        self.0
    }
}

/// A map from numbers, such as rows and records.
pub type NumMap<K, V> = std::collections::HashMap<K, V, std::hash::BuildHasherDefault<Mixer>>;

#[test]
fn saved_numbers_stay_what_they_were_in_the_first_versions() {
    let b: Vec<u8> = (0..1000u32).map(|i| (i % 251) as u8).collect();
    let want: [(usize, u64, u64); 9] = [
        (0, 0, 0x832f_f0d4_5093_5050),
        (1, 0, 0x0a83_f2d1_2a83_f19b),
        (3, 7, 0xbe28_bf0a_c8cb_15c1),
        (7, 0, 0xe8ad_ea10_d9f2_79fe),
        (8, 0, 0xfd56_9797_54e8_4caf),
        (8, 7, 0x1362_a4a8_815a_8288),
        (13, 0, 0x146d_8206_d903_1ec3),
        (1000, 7, 0x3ad1_f364_58d3_0bbb),
        (1000, u64::MAX, 0x5ff1_cd95_5775_24e8),
    ];
    for (n, seed, sum) in want {
        assert_eq!(digest(&b[..n], seed), sum, "{n} bytes, seed {seed}");
    }
}
