//! The one place with `unsafe`: looking for two bytes that are a fixed distance apart, 32 places at a time.
#![allow(unsafe_code)]

/// Calls `hit` for each place `p` in `from..end`, in order, where `hay[p]` is one of `first` and `hay[p + gap]` is one of
/// `last`. Stops and says true once `hit` does. Panics if a byte at `end - 1 + gap` would be outside `hay`.
#[inline(always)]
pub fn each_pair(hay: &[u8], from: usize, end: usize, gap: usize, first: [u8; 2], last: [u8; 2], hit: impl FnMut(usize) -> bool) -> bool {
    if from >= end {
        return false;
    }
    assert!(gap < hay.len() && end <= hay.len() - gap);
    #[cfg(target_arch = "x86_64")]
    if std::is_x86_feature_detected!("avx2") {
        // SAFETY: the processor has AVX2, and `end + gap <= hay.len()` was checked above.
        return unsafe { avx2::each_pair(hay, from, end, gap, first, last, hit) };
    }
    plain(hay, from, end, gap, first, last, hit)
}

/// The same for processors without AVX2. The masks are made in a way that compilers turn into what the processor has.
pub(crate) fn plain(
    hay: &[u8],
    from: usize,
    end: usize,
    gap: usize,
    first: [u8; 2],
    last: [u8; 2],
    mut hit: impl FnMut(usize) -> bool,
) -> bool {
    let (a, b) = (&hay[from..end], &hay[from + gap..end + gap]);
    for (n, (x, y)) in a.chunks(32).zip(b.chunks(32)).enumerate() {
        let mut bits = 0u32;
        for (k, (&c, &e)) in x.iter().zip(y).enumerate() {
            bits |= u32::from(((c == first[0]) | (c == first[1])) & ((e == last[0]) | (e == last[1]))) << k;
        }
        while bits != 0 {
            if hit(from + n * 32 + bits.trailing_zeros() as usize) {
                return true;
            }
            bits &= bits - 1;
        }
    }
    false
}

#[cfg(target_arch = "x86_64")]
mod avx2 {
    use std::arch::x86_64::*;

    /// # Safety
    /// The processor must have AVX2, and `end + gap` must not be more than `hay.len()`.
    #[target_feature(enable = "avx2")]
    pub unsafe fn each_pair(
        hay: &[u8],
        from: usize,
        end: usize,
        gap: usize,
        first: [u8; 2],
        last: [u8; 2],
        mut hit: impl FnMut(usize) -> bool,
    ) -> bool {
        let one = |c: u8| _mm256_set1_epi8(c.cast_signed());
        let (fa, fb, la, lb) = (one(first[0]), one(first[1]), one(last[0]), one(last[1]));
        let mut at = from;
        while end - at >= 32 {
            // SAFETY: `at + 32 <= end` and `end + gap <= hay.len()`, so both blocks lie inside `hay`.
            let (a, b) =
                unsafe { (_mm256_loadu_si256(hay.as_ptr().add(at).cast()), _mm256_loadu_si256(hay.as_ptr().add(at + gap).cast())) };
            let is_first = _mm256_or_si256(_mm256_cmpeq_epi8(a, fa), _mm256_cmpeq_epi8(a, fb));
            let is_last = _mm256_or_si256(_mm256_cmpeq_epi8(b, la), _mm256_cmpeq_epi8(b, lb));
            let mut bits = _mm256_movemask_epi8(_mm256_and_si256(is_first, is_last)).cast_unsigned();
            while bits != 0 {
                if hit(at + bits.trailing_zeros() as usize) {
                    return true;
                }
                bits &= bits - 1;
            }
            at += 32;
        }
        super::plain(hay, at, end, gap, first, last, hit)
    }
}

#[test]
fn both_ways_find_the_same_places() {
    let hay: Vec<u8> = (0..500u64).map(|i| b"abAB."[(crate::digest::mix64(i + 1) % 5) as usize]).collect();
    for gap in [0, 1, 2, 31, 32, 33, 100] {
        for from in [0, 1, 31, 40] {
            for end in [from, from + 1, from + 31, from + 32, from + 33, from + 200, hay.len() - gap] {
                let want: Vec<usize> =
                    (from..end).filter(|&p| matches!(hay[p], b'a' | b'A') && matches!(hay[p + gap], b'b' | b'B')).collect();
                let (mut one, mut two) = (Vec::new(), Vec::new());
                assert!(!each_pair(&hay, from, end, gap, *b"aA", *b"bB", |p| {
                    one.push(p);
                    false
                }));
                assert!(!plain(&hay, from, end, gap, *b"aA", *b"bB", |p| {
                    two.push(p);
                    false
                }));
                assert!(one == want && two == want, "gap {gap}, {from}..{end}");
                assert_eq!(each_pair(&hay, from, end, gap, *b"aA", *b"bB", |_| true), !want.is_empty());
            }
        }
    }
}

#[test]
#[should_panic]
fn a_place_outside_is_refused() {
    each_pair(&[0; 64], 0, 64, 1, [0; 2], [0; 2], |_| false);
}
