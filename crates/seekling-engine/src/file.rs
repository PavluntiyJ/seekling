//! The index file. A file is read as hostile input: every count, offset and row number is checked before use, and so is every
//! rule the rest of the engine relies on. The checksum only finds damage: anyone can compute it. Anything wrong means the index
//! is rebuilt.
//!
//! Header (64 bytes, little-endian): magic `SFINDEX1`, serial, journal, next USN, rows, name bytes, order rows, checksum of the
//! rest. Then the columns in declaration order.

use crate::digest::{NumMap, digest};
use crate::index::*;
use crate::text::u64_at;
use rayon::prelude::*;
use std::cmp::Ordering;

pub const MAGIC: [u8; 8] = *b"SFINDEX1";
const HEAD: usize = 64;
const ROW: usize = 4 + 4 + 4 + 2 + 8 + 4 + 1;

/// Why an index file was refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BadFile {
    pub why: &'static str,
}

impl std::fmt::Display for BadFile {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.why)
    }
}
impl std::error::Error for BadFile {}

/// Writes the index compacted, so the file never holds dead rows.
pub fn save(ix: &Index) -> Vec<u8> {
    if ix.dead > 0 || ix.base < ix.len() { save_flat(&ix.compact()) } else { save_flat(ix) }
}

pub(crate) fn save_flat(ix: &Index) -> Vec<u8> {
    fn put<const N: usize, T: Copy>(out: &mut Vec<u8>, xs: &[T], le: fn(T) -> [u8; N]) {
        out.extend(xs.iter().flat_map(|&x| le(x)));
    }
    let n = ix.len();
    let mut out = Vec::with_capacity(HEAD + ix.names.len() + n * (ROW + 4) + 4);
    out.extend_from_slice(&MAGIC);
    put(&mut out, &[ix.serial, ix.journal, ix.next_usn, n as u64, ix.names.len() as u64, ix.order.len() as u64, 0], u64::to_le_bytes);
    out.extend_from_slice(&ix.names);
    put(&mut out, &ix.off, u32::to_le_bytes);
    put(&mut out, &ix.parent, u32::to_le_bytes);
    put(&mut out, &ix.rec, u32::to_le_bytes);
    put(&mut out, &ix.seq, u16::to_le_bytes);
    put(&mut out, &ix.size, u64::to_le_bytes);
    put(&mut out, &ix.mtime, u32::to_le_bytes);
    out.extend_from_slice(&ix.flags);
    put(&mut out, &ix.order, u32::to_le_bytes);
    let sum = checksum(&out);
    out[56..64].copy_from_slice(&sum.to_le_bytes());
    out
}

pub(crate) fn checksum(d: &[u8]) -> u64 {
    digest(&d[HEAD..], digest(&d[..56], 0))
}

/// Room for `n` rows and some new ones. Without it the first new row would double every column.
fn room<T>(n: usize) -> Vec<T> {
    Vec::with_capacity(n + n / 32 + 4096)
}

/// The numbers of `N` bytes in `column`.
fn numbers<const N: usize, T>(column: &[u8], le: fn([u8; N]) -> T) -> Vec<T> {
    let mut out = room(column.len() / N);
    out.extend(column.as_chunks::<N>().0.iter().map(|b| le(*b)));
    out
}

fn need(ok: bool, why: &'static str) -> Result<(), BadFile> {
    if ok { Ok(()) } else { Err(BadFile { why }) }
}

pub fn load(d: &[u8]) -> Result<Index, BadFile> {
    need(d.len() >= HEAD, "the file is too short")?;
    need(d[..8] == MAGIC, "not a Seekling index")?;
    let word = |i: usize| u64_at(d, 8 + i * 8);
    let (n, text) = (word(3), word(4));
    need(n < 0xFFFF_FFF0 && text < 0xFFFF_FFFF && word(5) == n, "bad counts")?;
    // Both are below 2^32, so nothing here can wrap around.
    let (n, text) = (n as usize, text as usize);
    need(d.len() == HEAD + text + n * (ROW + 4) + 4, "the file is cut short")?;
    // It was measured above, so every column is there.
    let mut rest = &d[HEAD..];
    let mut next = |bytes: usize| rest.split_off(..bytes).unwrap_or_default();
    let columns = [text, (n + 1) * 4, n * 4, n * 4, n * 2, n * 8, n * 4, n, n * 4].map(&mut next);
    let mut names = vec![];
    let [mut off, mut parent, mut rec, mut mtime, mut order] = [const { vec![] }; 5];
    let (mut seq, mut size, mut flags) = (vec![], vec![], vec![]);
    let mut sum = 0;
    // Most of the time goes into touching new memory for the first time, which the cores can do together.
    rayon::scope(|s| {
        s.spawn(|_| names = numbers(columns[0], |[b]| b));
        s.spawn(|_| off = numbers(columns[1], u32::from_le_bytes));
        s.spawn(|_| parent = numbers(columns[2], u32::from_le_bytes));
        s.spawn(|_| rec = numbers(columns[3], u32::from_le_bytes));
        s.spawn(|_| seq = numbers(columns[4], u16::from_le_bytes));
        s.spawn(|_| size = numbers(columns[5], u64::from_le_bytes));
        s.spawn(|_| mtime = numbers(columns[6], u32::from_le_bytes));
        s.spawn(|_| flags = numbers(columns[7], |[b]| b));
        s.spawn(|_| order = numbers(columns[8], u32::from_le_bytes));
        sum = checksum(d);
    });
    need(sum == word(6), "the checksum is wrong")?;
    need(off[0] == 0 && off[n] as usize == text, "bad name table")?;
    // They are in order, so it would be the last one.
    need(rec.last() != Some(&NONE), "a record without a number")?;
    let mut seen = vec![false; n];
    for i in 0..n {
        need(off[i] < off[i + 1] && off[i + 1] as usize <= text && names[off[i + 1] as usize - 1] == 0, "bad name table")?;
        need(parent[i] == NONE || ((parent[i] as usize) < n && parent[i] as usize != i), "bad parent")?;
        need(i == 0 || rec[i - 1] <= rec[i], "records out of order")?;
        need(flags[i] & F_DEAD == 0, "dead row")?;
        need((order[i] as usize) < n && !seen[order[i] as usize], "bad order")?;
        seen[order[i] as usize] = true;
        need(parent[i] == NONE || flags[parent[i] as usize] & F_DIR != 0, "a file as a parent")?;
    }
    let ix = Index {
        names,
        off,
        parent,
        rec,
        seq,
        size,
        mtime,
        flags,
        order,
        base: n,
        dead: 0,
        late: NumMap::default(),
        late_prev: NumMap::default(),
        serial: word(0),
        journal: word(1),
        next_usn: word(2),
    };
    if n == 0 {
        return Ok(ix);
    }
    let top = ix.root();
    need(top != NONE && ix.parent[top as usize] == NONE && ix.is_dir(top as usize), "no root folder")?;
    need(!depths(&ix.parent, top).contains(&LOOSE), "a file outside the root folder")?;
    need(names_fit(&ix), "bad names")?;
    Ok(ix)
}

/// Whether no name is empty, "." or "..", or holds a zero, and all are marked right as ASCII or not and in order. Looks at
/// every name twice, so it uses all cores. `\` and `/` pass: names on drives that Linux has written can hold them.
fn names_fit(ix: &Index) -> bool {
    (0..ix.len()).into_par_iter().with_min_len(16_384).all(|i| {
        let name = ix.name(i);
        let sorted = i == 0 || cmp_fold(ix.name(ix.order[i - 1] as usize), ix.name(ix.order[i] as usize)) != Ordering::Greater;
        usable_name(name) && name.is_ascii() == (ix.flags[i] & F_WIDE == 0) && sorted
    })
}
