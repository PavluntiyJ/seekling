//! Runs a query over an index. Rows are tested in chunks on all cores; each chunk fills one run of a bit set, so there is no
//! shared state and no allocation per match.

use crate::index::*;
use crate::query::{Leaf, Node, Query};
use crate::runs::run_flags;
use crate::search_fast::*;
use crate::simd;
use crate::text::{fold, fold_into, fold_text, has_wide};
use rayon::prelude::*;
use regex::bytes::Regex;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

/// 64-bit words per chunk: 16,384 rows.
pub const CHUNK: usize = 256;
pub(crate) const CHUNK_ROWS: usize = CHUNK * 64;
/// A bit for each row of a chunk.
pub(crate) type Bits = [u64; CHUNK];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SortBy {
    Name,
    Path,
    Size,
    Date,
}

/// Whether a search is still wanted: its number is that of the newest one.
#[derive(Clone, Copy)]
pub(crate) struct Wanted<'a>(pub &'a AtomicU64, pub u64);

impl Wanted<'_> {
    pub fn still(self) -> bool {
        self.0.load(Relaxed) == self.1
    }
}

/// Whether `hay`, in any case, contains folded `needle`.
pub(crate) fn has(hay: &[u8], needle: &[u8]) -> bool {
    let (Some(&first), Some(&last)) = (needle.first(), needle.last()) else { return true };
    let n = needle.len();
    // Most names are short, so nothing is prepared here.
    hay.windows(n).any(|w| fold(w[0]) == first && fold(w[n - 1]) == last && fold_eq(w, needle))
}

/// Whether `hay` contains `needle` as it is written.
pub(crate) fn has_plain(hay: &[u8], needle: &[u8]) -> bool {
    needle.is_empty() || hay.windows(needle.len()).any(|w| w == needle)
}

/// Whether `a`, in any case, is folded `b`.
#[inline(always)]
pub(crate) fn fold_eq(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(&x, &y)| fold(x) == y)
}

pub(crate) fn starts(name: &[u8], text: &[u8]) -> bool {
    name.get(..text.len()).is_some_and(|b| fold_eq(b, text))
}

pub(crate) fn ends(name: &[u8], text: &[u8]) -> bool {
    name.len() >= text.len() && fold_eq(&name[name.len() - text.len()..], text)
}

/// `*` matches any run and `?` one character, but after a zero byte both only themselves. Linear in practice: only the last star backtracks.
pub fn wild(name: &[u8], pat: &[u8]) -> bool {
    let (mut i, mut j) = (0, 0);
    let mut star = None;
    let mut mark = 0;
    while i < name.len() {
        match pat.get(j) {
            Some(b'*') => {
                star = Some(j);
                mark = i;
                j += 1;
            }
            Some(0) if pat.get(j + 1) == Some(&name[i]) => {
                i += 1;
                j += 2;
            }
            Some(&c) if c == b'?' || (c != 0 && fold(name[i]) == c) => {
                i += if c == b'?' { char_len(name, i) } else { 1 };
                j += 1;
            }
            _ => {
                let Some(s) = star else { return false };
                j = s + 1;
                mark += 1;
                i = mark;
            }
        }
    }
    pat[j..].iter().all(|&c| c == b'*')
}

pub(crate) fn char_len(s: &[u8], at: usize) -> usize {
    1 + s[at + 1..].iter().take_while(|&&c| c & 0xC0 == 0x80).count()
}

pub(crate) fn ext_hit(name: &[u8], list: &[Vec<u8>]) -> bool {
    list.iter().any(|e| has_ext(name, e))
}

fn has_ext(name: &[u8], e: &[u8]) -> bool {
    name.len() > e.len() && name[name.len() - e.len() - 1] == b'.' && ends(name, e)
}

/// The folder path, with its closing separator, contains the text.
pub(crate) const UP_HAS: u8 = 1;
/// The folder path ends in the part of the text before its last separator.
pub(crate) const UP_ENDS: u8 = 2;

/// The place of the last separator, or the length if there is none.
pub(crate) fn last_slash(t: &[u8]) -> usize {
    t.iter().rposition(|&c| c == b'\\').unwrap_or(t.len())
}

/// The answer for one folder path ending in a separator.
fn folder_bits(path: &[u8], text: &[u8], cut: usize) -> u8 {
    let mut bits = if has(path, text) { UP_HAS } else { 0 };
    if cut < text.len() && ends(&path[..path.len() - 1], &text[..cut]) {
        bits |= UP_ENDS;
    }
    bits
}

/// Tests every folder once per `path:` term, so that rows only look at their folder's answer.
fn folders(ix: &Index, text: &[u8], wanted: Wanted) -> Vec<u8> {
    let mut out = vec![0; ix.len()];
    let cut = last_slash(text);
    if cut == text.len() || last_slash(&text[..cut]) == cut {
        mark_folders(ix, text, cut, &mut out, wanted);
        return out;
    }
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
            buf.clear();
            ix.path_into(i, &mut buf);
            buf.push(b'\\');
            *mark = folder_bits(if_wide(&buf, has_wide(&buf), &mut folded), text, cut);
        }
    });
    out
}

/// `name`, folded into `buf` if it is `wide`. The rest is folded as it is compared.
#[inline]
pub(crate) fn if_wide<'a>(name: &'a [u8], wide: bool, buf: &'a mut Vec<u8>) -> &'a [u8] {
    if wide {
        fold_into(name, buf);
        buf
    } else {
        name
    }
}

pub(crate) fn is_word_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b >= 128
}

fn has_word(hay: &[u8], needle: &[u8], exact_case: bool) -> bool {
    let n = needle.len();
    n > 0
        && hay.windows(n).enumerate().any(|(i, w)| {
            (if exact_case { w == needle } else { fold_eq(w, needle) })
                && (i == 0 || !is_word_byte(hay[i - 1]))
                && hay.get(i + n).is_none_or(|&c| !is_word_byte(c))
        })
}

fn utf8_char_count(b: &[u8]) -> u64 {
    b.iter().filter(|&&c| c & 0xC0 != 0x80).count() as u64
}

fn parent_depth(ix: &Index, i: usize) -> u64 {
    let mut d = 0;
    let mut at = ix.parent[i];
    while at != NONE && d < MAX_DEPTH as u64 {
        d += 1;
        at = ix.parent[at as usize];
    }
    d
}

/// 1 for every folder with something in it.
fn empty_flags(ix: &Index) -> Vec<u8> {
    let mut has_kid = vec![0; ix.len()];
    for (&p, &f) in ix.parent.iter().zip(&ix.flags) {
        if f & F_DEAD == 0 && p != NONE {
            has_kid[p as usize] = 1;
        }
    }
    has_kid
}

/// Marks the folders with this name, or with this path if the text has a separator.
fn exact_folders(ix: &Index, text: &[u8], wanted: Wanted) -> Vec<u8> {
    let trimmed = trim_slashes(text);
    let has_slash = trimmed.contains(&b'\\');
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
            let hit = if trimmed.is_empty() {
                // Only separators: `/` on Linux, which is a root of that name.
                ix.name(i) == b"\\"
            } else if has_slash {
                buf.clear();
                ix.path_into(i, &mut buf);
                fold_eq(if_wide(&buf, has_wide(&buf), &mut folded), trimmed)
            } else {
                fold_eq(if_wide(ix.name(i), ix.flags[i] & F_WIDE != 0, &mut folded), trimmed)
            };
            *mark = u8::from(hit);
        }
    });
    out
}

/// The text without the separators at its end.
pub(crate) fn trim_slashes(text: &[u8]) -> &[u8] {
    &text[..text.iter().rposition(|&c| c != b'\\').map_or(0, |n| n + 1)]
}

/// Whether one row passes one leaf. Name leaves over many rows use `scan` instead.
fn test_row(ix: &Index, regexes: &[Regex], l: &Leaf, i: usize, ups: &[u8], source: &[u8], buf: &mut Vec<u8>) -> bool {
    let f = ix.flags[i];
    let dir = f & F_DIR != 0;
    let up = ix.parent[i];
    let raw = ix.name(i);
    let wide = f & F_WIDE != 0;
    match l {
        Leaf::All => true,
        Leaf::Kind { dir: want } => dir == *want,
        Leaf::Size { lo, hi } => !dir && (*lo..=*hi).contains(&ix.size[i]),
        Leaf::Date { lo, hi } => (*lo..=*hi).contains(&ix.mtime[i]),
        Leaf::Ext(list) => !dir && ext_hit(if_wide(raw, wide, buf), list),
        Leaf::Name { text, ascii } => (wide || *ascii) && has(if_wide(raw, wide, buf), text),
        Leaf::Exact(text) => fold_eq(if_wide(raw, wide, buf), text),
        Leaf::Ends(text) => ends(if_wide(raw, wide, buf), text.strip_suffix(&[0]).unwrap_or(text)),
        Leaf::Wild(text) => wild(if_wide(raw, wide, buf), text),
        Leaf::Regex(k) => regexes[*k].is_match(raw),
        Leaf::Case(text) => has_plain(raw, text),
        Leaf::StartWith(text) => starts(if_wide(raw, wide, buf), text),
        Leaf::EndWith(text) => ends(if_wide(raw, wide, buf), text),
        Leaf::WholeWord { text, exact_case: true } => has_word(raw, text, true),
        Leaf::WholeWord { text, exact_case: false } => has_word(if_wide(raw, wide, buf), text, false),
        Leaf::InFolder(_) | Leaf::Parent(_) => up != NONE && ups[up as usize] & UP_HAS != 0,
        Leaf::Parents { lo, hi } => (*lo..=*hi).contains(&parent_depth(ix, i)),
        Leaf::Root => up == NONE || ix.parent[up as usize] == NONE,
        Leaf::Empty => dir && ups.get(i).is_none_or(|&n| n == 0),
        Leaf::Len { lo, hi } => (*lo..=*hi).contains(&utf8_char_count(raw)),
        Leaf::Attrib { want, mask } => f & mask == *want,
        Leaf::FileList(items) => {
            let mut folded = Vec::new();
            let name = if_wide(raw, wide, &mut folded);
            buf.clear();
            items.iter().any(|it| {
                if !it.contains(&b'\\') {
                    return wild(name, it);
                }
                if buf.is_empty() {
                    ix.path_into(i, buf);
                    if has_wide(buf) {
                        *buf = fold_text(buf);
                    }
                }
                wild(buf, it)
            })
        }
        Leaf::FileListName(text) => has(source, text),
        Leaf::Runs { .. } => ups.get(i).is_some_and(|&n| n != 0),
        Leaf::Path(text) => path_row(ix, text, last_slash(text), i, ups, buf),
    }
}

/// `path:` for one row. `ups` has the answers for the folders.
#[inline]
fn path_row(ix: &Index, text: &[u8], cut: usize, i: usize, ups: &[u8], buf: &mut Vec<u8>) -> bool {
    let p = ix.parent[i];
    if p == NONE {
        // A root can be a whole path, such as a share.
        return has(if_wide(ix.name(i), ix.flags[i] & F_WIDE != 0, buf), text);
    }
    let up = ups[p as usize];
    if up & UP_HAS != 0 {
        return true;
    }
    if cut == text.len() {
        // `mark_folders` already marked every matching file and directory in `ups`.
        return ups[i] & UP_HAS != 0;
    }
    // The text holds a separator, so it must end inside this name, right after its folder.
    up & UP_ENDS != 0 && starts(if_wide(ix.name(i), ix.flags[i] & F_WIDE != 0, buf), &text[cut + 1..])
}

/// Marks the rows in `from..to` whose name contains an ASCII `needle`, 32 bytes at a time. Only places where both the first and
/// the last byte fit are compared in full.
pub(crate) fn scan(ix: &Index, needle: &[u8], from: usize, to: usize, out: &mut Bits) {
    let hay = &ix.names[..];
    let n = needle.len();
    let both = |c: u8| [c, c.to_ascii_uppercase()];
    // The end of the name of the row last found: until there, a hit is one more in the same row.
    let mut row = from;
    let end = ix.off[to] as usize;
    simd::each_pair(hay, ix.off[from] as usize, (end + 1).saturating_sub(n), n - 1, both(needle[0]), both(needle[n - 1]), |p| {
        if fold_eq(&hay[p..p + n], needle) {
            if row + 32 < to && ix.off[row + 32] as usize <= p {
                row = locate_hit(&ix.off, row + 32, to, p);
            } else {
                while ix.off[row + 1] as usize <= p {
                    row += 1;
                }
            }
            let k = row - from;
            out[k >> 6] |= 1 << (k & 63);
        }
        false
    });
}

/// Whether `scan` can miss `needle` in a name that isn't ASCII. Only two letters outside ASCII have an ASCII lower case: the
/// dotted capital I and the Kelvin sign.
pub(crate) fn tricky(needle: &[u8]) -> bool {
    needle.iter().any(|&b| b == b'i' || b == b'k')
}

/// Whether a name has one of those two letters.
pub(crate) fn has_tricky(name: &[u8]) -> bool {
    name.iter().enumerate().any(|(k, c)| match c {
        0xC4 => name[k..].starts_with("\u{130}".as_bytes()),
        0xE2 => name[k..].starts_with("\u{212A}".as_bytes()),
        _ => false,
    })
}

/// The rows of a chunk that `scan` has to be helped with.
pub(crate) fn tricky_rows(ix: &Index, from: usize, to: usize) -> impl Iterator<Item = usize> + '_ {
    (from..to).filter(|&i| ix.flags[i] & (F_WIDE | F_DEAD) == F_WIDE && has_tricky(ix.name(i)))
}

/// Takes the rows that don't `pass` out of `keep`, whose first bit is row `from`.
#[inline(always)]
fn filter(keep: &mut [u64], from: usize, mut pass: impl FnMut(usize) -> bool) {
    for (w, word) in keep.iter_mut().enumerate() {
        let mut bits = *word;
        while bits != 0 {
            let low = bits.isolate_lowest_one();
            if !pass(from + w * 64 + bits.trailing_zeros() as usize) {
                *word &= !low;
            }
            bits &= !low;
        }
    }
}

fn set_bit(bits: &mut [u64], k: usize) {
    bits[k >> 6] |= 1 << (k & 63);
}

pub(crate) fn has_bit(bits: &[u64], i: usize) -> bool {
    bits[i >> 6] >> (i & 63) & 1 == 1
}

/// Fast path for `ext:` over a chunk when all extensions are ASCII. Says false, with nothing changed, if it can't answer. A
/// single extension uses `scan` on `.ext\0`; several short ones look back to the last `.` once and compare packed keys.
fn eval_ext(ix: &Index, list: &[Vec<u8>], from: usize, to: usize, keep: &mut [u64], few: u32) -> bool {
    if list.iter().any(|e| e.is_empty() || has_wide(e)) {
        return false;
    }
    let odd = list.iter().any(|e| tricky(e));
    let mut buf = Vec::new();
    let mut folded_hit = |i: usize| {
        odd && ix.flags[i] & F_WIDE != 0 && has_tricky(ix.name(i)) && {
            fold_into(ix.name(i), &mut buf);
            ext_hit(&buf, list)
        }
    };
    if let [e] = list {
        if few > 4096 {
            let mut hit = [0; CHUNK];
            scan(ix, &[b".", &e[..], &[0]].concat(), from, to, &mut hit);
            if odd {
                for i in tricky_rows(ix, from, to) {
                    if folded_hit(i) {
                        set_bit(&mut hit, i - from);
                    }
                }
            }
            for (k, h) in keep.iter_mut().zip(hit) {
                *k &= h;
            }
            filter(keep, from, |i| !ix.is_dir(i));
        } else {
            filter(keep, from, |i| !ix.is_dir(i) && (has_ext(ix.name(i), e) || folded_hit(i)));
        }
        return true;
    }
    // The names below are cut at their last dot, so `tar.gz` has to be looked for in the plain way.
    let longest = list.iter().map(Vec::len).max().unwrap_or(0);
    if longest > 8 || list.iter().any(|e| e.contains(&b'.')) {
        return false;
    }
    let packed: Vec<(u64, usize)> = list.iter().map(|e| (sort_key(e), e.len())).collect();
    let lens = packed.iter().fold(0u32, |m, p| m | 1 << p.1);
    filter(keep, from, |i| {
        if ix.is_dir(i) {
            return false;
        }
        let name = ix.name(i);
        let tail = &name[name.len().saturating_sub(longest + 1)..];
        let hit = tail.iter().rposition(|&c| c == b'.').is_some_and(|dot| {
            let ext = &tail[dot + 1..];
            lens >> ext.len() & 1 != 0 && {
                let key = sort_key(ext);
                packed.contains(&(key, ext.len()))
            }
        });
        hit || folded_hit(i)
    });
    true
}

/// What stays the same for all chunks of a search.
struct Search<'a> {
    ix: &'a Index,
    q: &'a Query,
    /// Those of the query, but for this thread alone: others would wait for the working memory of a shared `Regex`.
    regexes: &'a [Regex],
    /// For each leaf, what is known about its folders.
    ups: &'a [Vec<u8>],
    /// The folded path of the list that the index came from.
    source: &'a [u8],
}

impl Search<'_> {
    /// Clears from `keep` every row of the chunk that fails node `at`.
    fn eval(&self, at: u32, from: usize, to: usize, keep: &mut [u64]) {
        if keep.iter().fold(0, |any, w| any | w) == 0 {
            return;
        }
        let k = match self.q.nodes[at as usize] {
            Node::And(a, b) => {
                self.eval(a, from, to, keep);
                self.eval(b, from, to, keep);
                return;
            }
            Node::Or(a, b) => {
                let mut left = [0; CHUNK];
                let left = &mut left[..keep.len()];
                left.copy_from_slice(keep);
                self.eval(a, from, to, left);
                keep.iter_mut().zip(&*left).for_each(|(k, l)| *k &= !l);
                self.eval(b, from, to, keep);
                keep.iter_mut().zip(&*left).for_each(|(k, l)| *k |= l);
                return;
            }
            Node::Not(a) => {
                let mut hit = [0; CHUNK];
                let hit = &mut hit[..keep.len()];
                hit.copy_from_slice(keep);
                self.eval(a, from, to, hit);
                keep.iter_mut().zip(&*hit).for_each(|(k, h)| *k &= !h);
                return;
            }
            Node::Leaf(k) => k as usize,
        };
        let (ix, l, ups) = (self.ix, &self.q.leaves[k], &self.ups[k][..]);
        let mut buf = Vec::new();
        let few: u32 = keep.iter().map(|w| w.count_ones()).sum();
        match l {
            Leaf::Ext(list) if eval_ext(ix, list, from, to, keep, few) => return,
            Leaf::Path(text) => {
                let cut = last_slash(text);
                return filter(keep, from, |i| path_row(ix, text, cut, i, ups, &mut buf));
            }
            Leaf::Name { text, ascii: true } | Leaf::Ends(text) if few > 512 && !text.is_empty() => {
                let mut hit = [0; CHUNK];
                scan(ix, text, from, to, &mut hit);
                if tricky(text) {
                    for i in tricky_rows(ix, from, to) {
                        if test_row(ix, self.regexes, l, i, &[], self.source, &mut buf) {
                            set_bit(&mut hit, i - from);
                        }
                    }
                }
                keep.iter_mut().zip(hit).for_each(|(k, h)| *k &= h);
                return;
            }
            _ => {}
        }
        filter(keep, from, |i| test_row(ix, self.regexes, l, i, ups, self.source, &mut buf));
    }
}

/// The matching rows as a bit set, or an empty one if `stamp` moved on from `mine`.
pub fn find_bits(ix: &Index, q: &Query, stamp: &AtomicU64, mine: u64) -> Vec<u64> {
    find_bits_in(ix, q, &[], stamp, mine)
}

/// Same as `find_bits`, with `source` as the path of the list that the index came from, if it did.
pub fn find_bits_in(ix: &Index, q: &Query, source: &[u8], stamp: &AtomicU64, mine: u64) -> Vec<u64> {
    let wanted = Wanted(stamp, mine);
    if !wanted.still() {
        return vec![];
    }
    if let Node::Leaf(k) = q.nodes[q.root as usize]
        && let Leaf::Exact(text) = &q.leaves[k as usize]
        && text.is_ascii()
    {
        return exact_ascii(ix, text, wanted);
    }
    let mut ups = Vec::with_capacity(q.leaves.len());
    for l in &q.leaves {
        ups.push(match l {
            Leaf::Path(text) => folders(ix, text, wanted),
            Leaf::InFolder(text) => inside_folders(ix, text, wanted),
            Leaf::Parent(text) => exact_folders(ix, text, wanted),
            Leaf::Empty => empty_flags(ix),
            Leaf::Runs { lo, hi } => run_flags(ix, &q.counted, *lo, *hi),
            _ => vec![],
        });
        if !wanted.still() {
            return vec![];
        }
    }
    let n = ix.len();
    let source = fold_text(source);
    let regexes: Vec<OnceLock<Vec<Regex>>> = (0..rayon::current_num_threads()).map(|_| OnceLock::new()).collect();
    let mut out = vec![0u64; n.div_ceil(64)];
    out.par_chunks_mut(CHUNK).enumerate().for_each(|(c, words)| {
        if !wanted.still() {
            return;
        }
        let from = c * CHUNK_ROWS;
        let to = n.min(from + CHUNK_ROWS);
        for (word, flags) in words.iter_mut().zip(ix.flags[from..to].chunks(64)) {
            *word = flags.iter().enumerate().fold(0, |w, (k, f)| w | u64::from(f & F_DEAD == 0) << k);
        }
        let thread = rayon::current_thread_index().unwrap_or(0) % regexes.len();
        let regexes = regexes[thread].get_or_init(|| q.regexes.clone());
        Search { ix, q, regexes, ups: &ups, source: &source }.eval(q.root, from, to, words);
    });
    if wanted.still() { out } else { vec![] }
}

pub fn count_bits(bits: &[u64]) -> usize {
    bits.iter().map(|w| w.count_ones() as usize).sum()
}

/// The found rows in name order. A few are taken straight out of the bit set: sorting a handful of names costs less than reading
/// the entire order column. The cap also bounds the time spent in a sort that can't be cancelled.
pub fn pick(bits: &[u64], ix: &Index, count: usize, stamp: &AtomicU64, mine: u64) -> Vec<u32> {
    let wanted = Wanted(stamp, mine);
    if count == 0 || !wanted.still() {
        return vec![];
    }
    if count <= 2048 && count * 256 < ix.len() {
        let mut out = Vec::with_capacity(count);
        for (w, &word) in bits.iter().enumerate() {
            if w & 4095 == 0 && !wanted.still() {
                return vec![];
            }
            let mut mask = word;
            while mask != 0 {
                out.push((w * 64) as u32 + mask.trailing_zeros());
                mask &= mask - 1;
            }
        }
        ix.sort_names(&mut out);
        return out;
    }
    in_name_order(ix, wanted, |r| has_bit(bits, r as usize))
}

/// The rows that `pass`, in name order, or fewer if the search is no longer wanted.
fn in_name_order(ix: &Index, wanted: Wanted, pass: impl Fn(u32) -> bool + Sync) -> Vec<u32> {
    // Each part goes where it would be if every row passed, and then they are moved together. Memory of its own for each part
    // would stay with the program.
    let mut out = vec![0; ix.order.len()];
    let parts = out.par_chunks_mut(CHUNK_ROWS).zip(ix.order.par_chunks(CHUNK_ROWS)).map(|(out, part)| {
        let mut n = 0;
        if wanted.still() {
            // Every row is written and the next one takes its place unless it passed: nobody can guess which will.
            for &r in part {
                out[n] = r;
                n += usize::from(pass(r));
            }
        }
        n
    });
    let parts: Vec<usize> = parts.collect();
    if !wanted.still() {
        return vec![];
    }
    let mut end = 0;
    for (c, n) in parts.into_iter().enumerate() {
        let from = c * CHUNK_ROWS;
        out.copy_within(from..from + n, end);
        end += n;
    }
    out.truncate(end);
    if end < out.capacity() / 2 {
        out.shrink_to_fit();
    }
    out
}

/// What sorting needs from the index, so that the sorting itself can go on after its lock is let go.
#[derive(Debug, Default)]
pub struct Sortable {
    pub ks: Vec<Ranked>,
    /// For the path order: every folder and its parent row, in name order. The keys are parent rows then.
    dirs: Vec<(u32, u32)>,
    rows: usize,
}

/// Sort keys for `rows`, which are in name order.
pub fn keys(ix: &Index, rows: &[u32], by: SortBy, stamp: &AtomicU64, mine: u64) -> Sortable {
    let wanted = Wanted(stamp, mine);
    let mut ks = vec![Ranked::default(); rows.len()];
    ks.par_chunks_mut(CHUNK_ROWS).zip(rows.par_chunks(CHUNK_ROWS)).for_each(|(ks, rows)| {
        if !wanted.still() {
            return;
        }
        for (k, &r) in ks.iter_mut().zip(rows) {
            let i = r as usize;
            let key = match by {
                SortBy::Name => 0,
                SortBy::Size if ix.is_dir(i) => 0,
                SortBy::Size => ix.size[i],
                SortBy::Date => ix.mtime[i].into(),
                SortBy::Path => ix.parent[i].into(),
            };
            *k = Ranked { key, row: r };
        }
    });
    let mut dirs = vec![];
    if by == SortBy::Path {
        dirs = in_name_order(ix, wanted, |r| ix.flags[r as usize] & (F_DIR | F_DEAD) == F_DIR);
    }
    let dirs = dirs.iter().map(|&r| (r, ix.parent[r as usize])).collect();
    if wanted.still() { Sortable { ks, dirs, rows: ix.len() } } else { Sortable::default() }
}

impl Sortable {
    /// Turns parent rows into their places in the tree. Other keys stay.
    pub fn settle(&mut self) {
        if self.dirs.is_empty() {
            return;
        }
        let ranks = dir_ranks(&self.dirs, self.rows);
        self.ks.par_iter_mut().with_min_len(CHUNK_ROWS).for_each(|k| {
            k.key = if k.key == NONE.into() { 0 } else { ranks[k.key as usize].into() };
        });
    }
}

/// The rows by key; equal keys stay in the order they came in.
pub fn sorted(mut ks: Vec<Ranked>) -> Vec<u32> {
    if ks.len() >= 1024 {
        ks = by_digits(ks);
    } else {
        ks.sort_by_key(|k| k.key);
    }
    ks.iter().map(|k| k.row).collect()
}

/// `rows`, which are in name order, sorted by a column.
pub fn order_by(ix: &Index, rows: &[u32], by: SortBy) -> Vec<u32> {
    if by == SortBy::Name {
        return rows.to_vec();
    }
    let mut s = keys(ix, rows, by, &AtomicU64::new(1), 1);
    s.settle();
    sorted(s.ks)
}

/// The place of every folder in a walk of the tree in name order. `dirs` has folders and their parents in name order, out of
/// `rows` rows.
fn dir_ranks(dirs: &[(u32, u32)], rows: usize) -> Vec<u32> {
    // Where the folders in each folder begin in `list`. They end where those of the next row begin.
    let mut start = vec![0u32; rows + 1];
    for &(_, up) in dirs.iter().filter(|d| d.1 != NONE) {
        start[up as usize] += 1;
    }
    let mut sum = 0;
    for n in &mut start {
        sum += *n;
        *n = sum;
    }
    let mut list = vec![0u32; dirs.len()];
    let mut stack = Vec::new();
    // From the last to the first, so that every beginning moves from the end to its place.
    for &(row, up) in dirs.iter().rev() {
        if up == NONE {
            stack.push(row);
        } else {
            start[up as usize] -= 1;
            list[start[up as usize] as usize] = row;
        }
    }
    let mut rank = vec![0u32; rows];
    let mut next = 1;
    while let Some(d) = stack.pop() {
        let d = d as usize;
        rank[d] = next;
        next += 1;
        stack.extend(list[start[d] as usize..start[d + 1] as usize].iter().rev());
    }
    rank
}

/// Whether a change to `rows` can affect the shown results of `q`. Says yes when in doubt.
pub fn any_match(ix: &Index, q: &Query, rows: &[u32]) -> bool {
    // A folder or structural term depends on other rows, so any change might matter.
    let far = |l: &Leaf| {
        matches!(
            l,
            Leaf::Path(_)
                | Leaf::InFolder(_)
                | Leaf::Parent(_)
                | Leaf::Empty
                | Leaf::FileList(_)
                | Leaf::FileListName(_)
                | Leaf::Runs { .. }
        )
    };
    if rows.len() > 4096 || q.leaves.iter().any(far) {
        return true;
    }
    // A folder that was renamed or moved: every path below it reads differently now.
    rows.iter().map(|&r| r as usize).any(|i| (ix.is_dead(i) && ix.is_dir(i)) || may(ix, q, q.root, i, true))
}

/// Whether node `at` is or was `want` for a row that changed. Its name is known, but its old size, date and attributes are not,
/// so those terms may have been either.
fn may(ix: &Index, q: &Query, at: u32, i: usize, want: bool) -> bool {
    match q.nodes[at as usize] {
        Node::And(a, b) if want => may(ix, q, a, i, true) && may(ix, q, b, i, true),
        Node::And(a, b) => may(ix, q, a, i, false) || may(ix, q, b, i, false),
        Node::Or(a, b) if want => may(ix, q, a, i, true) || may(ix, q, b, i, true),
        Node::Or(a, b) => may(ix, q, a, i, false) && may(ix, q, b, i, false),
        Node::Not(a) => may(ix, q, a, i, !want),
        Node::Leaf(k) => match &q.leaves[k as usize] {
            Leaf::Size { .. } | Leaf::Date { .. } | Leaf::Attrib { .. } => true,
            l => test_row(ix, &q.regexes, l, i, &[], &[], &mut Vec::new()) == want,
        },
    }
}
