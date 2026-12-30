//! Unpacking of deflate streams under limits, and the checksum that ZIP archives have.

use miniz_oxide::inflate::TINFLStatus;
use miniz_oxide::inflate::core::inflate_flags::*;
use miniz_oxide::inflate::core::{DecompressorOxide, decompress};

/// How unpacking ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum End {
    /// All of it, and the checksum is right if there is one. More bytes may follow in the input.
    Done,
    /// The stream is whole, but its checksum is wrong.
    Differs,
    /// The input ended before the stream did.
    Short,
    /// There is more than the limit.
    Full,
    /// Damaged, or cut into too many blocks.
    Bad,
}

/// Unpacks a stream, with the header and checksum of zlib if `zlib`, into at most `limit` bytes. Gives back what there is
/// even if it ends badly.
pub(crate) fn inflate(data: &[u8], limit: usize, max_blocks: Option<usize>, zlib: bool) -> (Vec<u8>, End) {
    let mut flags = TINFL_FLAG_USING_NON_WRAPPING_OUTPUT_BUF;
    if zlib {
        flags |= TINFL_FLAG_PARSE_ZLIB_HEADER | TINFL_FLAG_COMPUTE_ADLER32;
    }
    if max_blocks.is_some() {
        flags |= TINFL_FLAG_STOP_ON_BLOCK_BOUNDARY;
    }
    // A guess, so that a few bytes can't claim much memory. It doubles as it fills up.
    let mut out = vec![0; limit.min(data.len().saturating_mul(4).clamp(4096, 1 << 20))];
    let mut state = Box::<DecompressorOxide>::default();
    let (mut read, mut wrote, mut blocks) = (0, 0, 1);
    let end = loop {
        let (status, took, made) = decompress(&mut state, &data[read..], &mut out, wrote, flags);
        read += took;
        wrote += made;
        match status {
            TINFLStatus::Done => break End::Done,
            TINFLStatus::Adler32Mismatch => break End::Differs,
            TINFLStatus::HasMoreOutput if out.len() >= limit => break End::Full,
            TINFLStatus::HasMoreOutput => out.resize(limit.min(out.len() * 2), 0),
            TINFLStatus::BlockBoundary => {
                blocks += 1;
                if max_blocks.is_some_and(|max| blocks > max) {
                    break End::Bad;
                }
            }
            TINFLStatus::NeedsMoreInput | TINFLStatus::FailedCannotMakeProgress => break End::Short,
            _ => break End::Bad,
        }
    };
    out.truncate(wrote);
    (out, end)
}

/// `TABLES[k][b]` is the checksum of byte `b` with `k` zeros after it.
static TABLES: [[u32; 256]; 8] = {
    let mut t = [[0; 256]; 8];
    let mut b = 0;
    while b < 256 {
        let mut c = b as u32;
        let mut k = 0;
        while k < 8 {
            c = if c & 1 != 0 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 };
            k += 1;
        }
        t[0][b] = c;
        b += 1;
    }
    let mut k = 1;
    while k < 8 {
        let mut b = 0;
        while b < 256 {
            let c = t[k - 1][b];
            t[k][b] = t[0][(c & 0xFF) as usize] ^ (c >> 8);
            b += 1;
        }
        k += 1;
    }
    t
};

pub(crate) fn crc32(b: &[u8]) -> u32 {
    let (words, rest) = b.as_chunks::<8>();
    let mut c = !0u32;
    for w in words {
        let x = u64::from_le_bytes(*w) ^ u64::from(c);
        c = x.to_le_bytes().iter().zip(TABLES.iter().rev()).fold(0, |c, (&b, t)| c ^ t[b as usize]);
    }
    !rest.iter().fold(c, |c, &b| TABLES[0][((c ^ u32::from(b)) & 0xFF) as usize] ^ (c >> 8))
}

#[cfg(test)]
mod tests {
    use super::*;
    use miniz_oxide::deflate::{compress_to_vec, compress_to_vec_zlib};

    #[test]
    fn crc32_has_its_known_value() {
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
        assert_eq!(crc32(b""), 0);
        assert_eq!(crc32(b"a"), 0xE8B7_BE43);
    }

    #[test]
    fn limits_are_exact_and_every_end_is_told_apart() {
        let text: Vec<u8> = (0..300_000u64).map(|i| (crate::digest::mix64(i / 3) % 61) as u8).collect();
        for blocks in [None, Some(200_000)] {
            for n in [0, 1, 4096, 4097, 300_000] {
                let (raw, z) = (compress_to_vec(&text[..n], 6), compress_to_vec_zlib(&text[..n], 6));
                assert!(inflate(&raw, n, blocks, false) == (text[..n].to_vec(), End::Done));
                assert!(inflate(&z, n, blocks, true) == (text[..n].to_vec(), End::Done));
                if n > 0 {
                    assert!(inflate(&raw, n - 1, blocks, false) == (text[..n - 1].to_vec(), End::Full));
                }
                let mut wrong = z.clone();
                *wrong.last_mut().unwrap() ^= 1;
                assert_eq!(inflate(&wrong, n, blocks, true).1, End::Differs);
                assert_eq!(inflate(&z[..z.len() - 1], n, blocks, true).1, End::Short);
            }
        }
        assert_eq!(inflate(&[7], 10, None, false).1, End::Bad);
        assert_eq!(inflate(&[], 10, None, false).1, End::Short);
    }

    #[test]
    fn empty_blocks_are_counted() {
        // Stored blocks of no bytes, and a last one.
        let mut d = [0, 0, 0, 0xFF, 0xFF].repeat(10);
        d.extend([1, 0, 0, 0xFF, 0xFF]);
        assert_eq!(inflate(&d, 10, Some(11), false).1, End::Done);
        assert_eq!(inflate(&d, 10, Some(10), false).1, End::Bad);
        assert_eq!(inflate(&d, 10, None, false).1, End::Done);
    }
}
