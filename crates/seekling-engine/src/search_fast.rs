//! The parts of a search that answer for many rows at once.

use crate::index::*;
use crate::search::*;
use crate::text::has_wide;
use rayon::prelude::*;
use std::cmp::Ordering;

/// The answer for this folder also depends on the folders above it.
const PENDING: u8 = 4;
/// The folder's name starts with the part of the text after its separator.
const RIGHT: u8 = 8;

/// A term with one separator matches at a parent/child boundary. Remember separately whether a folder can be the left or the
/// right of that boundary.
fn local_mark(name: &[u8], text: &[u8], cut: usize) -> u8 {
    let mut bits = PENDING;
    if ends(name, &text[..cut]) {
        bits |= UP_ENDS;
    }
    if starts(name, &text[cut + 1..]) {
        bits |= RIGHT;
    }
    bits
}

/// First compare just the names in parallel (with `scan` when `text` has no separator and is ASCII). Then follow each
/// unresolved directory chain to a known answer and propagate matches back down. When `cut == text.len()`, matching files are
/// also marked `UP_HAS` so that rows need no second scan.
pub(crate) fn mark_folders(ix: &Index, text: &[u8], cut: usize, out: &mut [u8], wanted: Wanted) {
    let no_slash = cut == text.len();
    let ascii_plain = no_slash && !text.is_empty() && !has_wide(text);
    out.par_chunks_mut(CHUNK_ROWS).enumerate().for_each(|(c, part)| {
        let from = c * CHUNK_ROWS;
        let mut buf = Vec::new();
        if ascii_plain {
            if !wanted.still() {
                return;
            }
            let to = from + part.len();
            let mut hit = [0u64; CHUNK];
            scan(ix, text, from, to, &mut hit);
            if tricky(text) {
                for i in tricky_rows(ix, from, to) {
                    if has(if_wide(ix.name(i), true, &mut buf), text) {
                        hit[(i - from) >> 6] |= 1 << (i & 63);
                    }
                }
            }
            for (k, mark) in part.iter_mut().enumerate() {
                let f = ix.flags[from + k];
                if f & F_DEAD == 0 {
                    *mark = if has_bit(&hit, k) { UP_HAS } else { waits(f) };
                }
            }
            return;
        }
        for (k, mark) in part.iter_mut().enumerate() {
            if k & 4095 == 0 && !wanted.still() {
                break;
            }
            let i = from + k;
            let f = ix.flags[i];
            if f & F_DEAD != 0 {
                continue;
            }
            let wide = f & F_WIDE != 0;
            if !no_slash {
                if f & F_DIR != 0 {
                    let name = if_wide(ix.name(i), wide, &mut buf);
                    *mark = local_mark(name, text, cut);
                    // A root can be a whole path, such as a share, with the text inside it.
                    if ix.parent[i] == NONE && has(name, text) {
                        *mark |= UP_HAS;
                    }
                }
            } else if text.is_empty() || (wide && has(if_wide(ix.name(i), true, &mut buf), text)) {
                // Only names that aren't ASCII can match a text that isn't.
                *mark = UP_HAS;
            } else {
                *mark = waits(f);
            }
        }
    });
    let pass = |up: u8, bits: u8| {
        let hit = (up | bits) & UP_HAS != 0 || (up & UP_ENDS != 0 && bits & RIGHT != 0);
        bits & UP_ENDS | if hit { UP_HAS } else { 0 }
    };
    hand_down(ix, out, wanted, pass);
}

fn waits(flags: u8) -> u8 {
    if flags & F_DIR != 0 { PENDING } else { 0 }
}

/// Gives every folder that is still `PENDING` its answer, which `pass` makes of that of the folder above and its own marks.
fn hand_down(ix: &Index, out: &mut [u8], wanted: Wanted, pass: impl Fn(u8, u8) -> u8) {
    let mut chain = [0u32; MAX_DEPTH];
    for i in 0..ix.parent.len().min(out.len()) {
        if i & 16_383 == 0 && !wanted.still() {
            return;
        }
        if out[i] & PENDING == 0 {
            continue;
        }
        // Most folders come after the one they are in.
        let up = if ix.parent[i] == NONE { 0 } else { out[ix.parent[i] as usize] };
        if up & PENDING == 0 {
            out[i] = pass(up, out[i]);
            continue;
        }
        let mut at = i as u32;
        let mut n = 0;
        while at != NONE && out[at as usize] & PENDING != 0 && n < MAX_DEPTH {
            chain[n] = at;
            n += 1;
            at = ix.parent[at as usize];
        }
        let mut up = if at == NONE { 0 } else { out[at as usize] };
        for &j in chain[..n].iter().rev() {
            up = pass(up, out[j as usize]);
            out[j as usize] = up;
        }
    }
}

/// Marks the folders that `infolder:` names and all below them. The text is whole folder names: it starts where a name does and
/// ends where one does, so `C:\src` is not `C:\src_backup`, and `src` is not `mysrc`. On Linux `/usr` is only the one at the top.
pub(crate) fn inside_folders(ix: &Index, text: &[u8], wanted: Wanted) -> Vec<u8> {
    let from_top = text.first() == Some(&b'\\') && has_top(ix);
    let text = trim_slashes(text);
    let needle = [text, b"\\"].concat();
    let n = needle.len();
    let last = &text[text.iter().rposition(|&c| c == b'\\').map_or(0, |cut| cut + 1)..];
    // Whether the text is at `at` in a path and starts where a name does.
    let name_at = |path: &[u8], at: usize| (at == 0 || needle[0] == b'\\' || path[at - 1] == b'\\') && fold_eq(&path[at..at + n], &needle);
    let mut out = vec![0; ix.len()];
    out.par_chunks_mut(CHUNK_ROWS).enumerate().for_each(|(c, part)| {
        let (mut buf, mut folded) = (Vec::new(), Vec::new());
        for (k, mark) in part.iter_mut().enumerate() {
            if k & 1023 == 0 && !wanted.still() {
                break;
            }
            let i = c * CHUNK_ROWS + k;
            if ix.flags[i] & (F_DIR | F_DEAD) != F_DIR {
                continue;
            }
            *mark = PENDING;
            // Below a root the folder must have the last name of the text, so few paths are put together.
            let root = ix.parent[i] == NONE;
            if !root && !fold_eq(if_wide(ix.name(i), ix.flags[i] & F_WIDE != 0, &mut folded), last) {
                continue;
            }
            buf.clear();
            ix.path_into(i, &mut buf);
            buf.push(b'\\');
            let path = if_wide(&buf, has_wide(&buf), &mut folded);
            if path.len() >= n {
                // A root can be a path of its own, such as a share, with the folder inside it.
                let end = path.len() - n;
                if (if root { 0 } else { end }..=end).any(|at| (at == 0 || !from_top) && name_at(path, at)) {
                    *mark = UP_HAS;
                }
            }
        }
    });
    hand_down(ix, &mut out, wanted, |up, _| up & UP_HAS);
    out
}

/// Whether the index begins at `/`, as those of Linux do. It is kept as `\`.
fn has_top(ix: &Index) -> bool {
    ix.parent.iter().enumerate().any(|(i, &up)| up == NONE && ix.name(i) == b"\\")
}

/// The row of the name at `pos`, which is known to be in `from..to`. Skips long gaps between hits in steps that double.
pub(crate) fn locate_hit(off: &[u32], from: usize, to: usize, pos: usize) -> usize {
    let mut lo = from;
    let mut step = 1;
    while step < to - lo && off[lo + step] as usize <= pos {
        lo += step;
        step *= 2;
    }
    let hi = to.min(lo + step);
    lo + off[lo + 1..hi].partition_point(|&o| o as usize <= pos)
}

/// The order column folds only ASCII. For i and k also check names outside the binary-search range whose Unicode lowercase can
/// be entirely ASCII.
pub(crate) fn exact_ascii(ix: &Index, text: &[u8], wanted: Wanted) -> Vec<u64> {
    let mut bits = vec![0u64; ix.len().div_ceil(64)];
    for (k, &r) in ix.order[ix.first_named(text)..].iter().enumerate() {
        if k & 4095 == 0 && !wanted.still() {
            return vec![];
        }
        let i = r as usize;
        if cmp_fold(ix.name(i), text) != Ordering::Equal {
            break;
        }
        if !ix.is_dead(i) {
            bits[i >> 6] |= 1 << (i & 63);
        }
    }
    if tricky(text) {
        bits.par_chunks_mut(CHUNK).enumerate().for_each(|(c, words)| {
            if !wanted.still() {
                return;
            }
            let from = c * CHUNK_ROWS;
            let mut buf = Vec::new();
            for i in tricky_rows(ix, from, ix.len().min(from + CHUNK_ROWS)) {
                if if_wide(ix.name(i), true, &mut buf) == text {
                    words[(i - from) >> 6] |= 1 << (i & 63);
                }
            }
        });
    }
    if wanted.still() { bits } else { vec![] }
}
