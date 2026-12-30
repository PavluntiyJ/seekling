//! Asks the disk what the index doesn't have: what is in a file, and when it was made or last read.

use crate::as_path;
use crate::scan::seconds;
use rayon::prelude::*;
use seekling_engine::*;
use std::fs::{self, File, Metadata, OpenOptions};
use std::os::unix::fs::{FileExt, MetadataExt, OpenOptionsExt};
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Condvar, Mutex, PoisonError};
use std::time::UNIX_EPOCH;

/// The most files whose contents one search reads.
pub const MAX_READ: usize = 100_000;

/// How many bytes the documents that are unpacked at the same time may need together. Otherwise a few made for it, one on each
/// core, could take all the memory there is.
pub(crate) const ROOM: usize = 1 << 30;

/// The most that unpacking makes of a byte, and the most that one PDF file keeps besides itself: what was unpacked, and text.
const SWELL: usize = 1032;
pub(crate) const PDF_KEEPS: usize = 83_886_080;

/// What a PDF file of this size may need. Nearly all are far below.
pub(crate) fn pdf_needs(size: usize) -> usize {
    size + size.saturating_mul(SWELL).min(PDF_KEEPS)
}

/// Memory that is lent out. Whoever asks for more than is left waits until some is given back.
#[derive(Debug)]
pub(crate) struct Room {
    left: Mutex<usize>,
    more: Condvar,
}

/// Gives the memory back when it goes, however that comes about.
pub(crate) struct Lent<'a>(&'a Room, usize);

impl Room {
    pub fn new(all: usize) -> Room {
        Room { left: Mutex::new(all), more: Condvar::new() }
    }

    /// `need` must not be more than there is at all.
    pub fn lend(&self, need: usize) -> Lent<'_> {
        let left = self.left.lock().unwrap_or_else(PoisonError::into_inner);
        *self.more.wait_while(left, |left| *left < need).unwrap_or_else(PoisonError::into_inner) -= need;
        Lent(self, need)
    }
}

impl Drop for Lent<'_> {
    fn drop(&mut self) {
        *self.0.left.lock().unwrap_or_else(PoisonError::into_inner) += self.1;
        self.0.more.notify_all();
    }
}

/// A query's late terms, ready for many files.
#[derive(Debug)]
pub struct Probe {
    asks: Vec<(Late, Option<Needle>)>,
    reads: bool,
    room: Room,
}

/// A character in Windows-1251, or nothing if it isn't there. Old Cyrillic text files are in it.
fn in_1251(c: char) -> Option<Vec<u8>> {
    Some(vec![match c {
        '\0'..='\x7F' => c as u8,
        'А'..='я' => (c as u32 - 0x410 + 0xC0) as u8,
        'Ё' => 0xA8,
        'ё' => 0xB8,
        'Є' => 0xAA,
        'є' => 0xBA,
        'І' => 0xB2,
        'і' => 0xB3,
        'Ї' => 0xAF,
        'ї' => 0xBF,
        'Ґ' => 0xA5,
        'ґ' => 0xB4,
        'Ў' => 0xA1,
        'ў' => 0xA2,
        '№' => 0xB9,
        '«' => 0xAB,
        '»' => 0xBB,
        _ => return None,
    }])
}

fn needle(text: &[u8], enc: Encoding) -> Needle {
    let mut n = Needle::for_encoding(text, enc);
    if !matches!(enc, Encoding::Auto | Encoding::Ansi) || (enc == Encoding::Auto && text.is_ascii()) {
        return n;
    }
    if let Some(chars) = both_cases(text).into_iter().map(|(low, up)| Some((in_1251(low)?, in_1251(up)?))).collect() {
        n.also(chars);
    }
    n
}

/// Whether a search that has the number `mine` is still the newest one.
#[derive(Clone, Copy)]
struct Wanted<'a>(&'a AtomicU64, u64);

impl Wanted<'_> {
    fn still(self) -> bool {
        self.0.load(Relaxed) == self.1
    }
}

/// No links, and no waiting for a pipe that nobody writes to.
const OPEN: i32 = libc::O_NOFOLLOW | libc::O_NONBLOCK | libc::O_NOCTTY;

/// When a file was made, in seconds since 1970. Some file systems don't know.
fn born(st: &Metadata) -> Option<u32> {
    let made = st.created().ok()?;
    Some(made.duration_since(UNIX_EPOCH).map_or(0, |t| seconds(t.as_secs().try_into().unwrap_or(i64::MAX))))
}

impl Probe {
    pub fn new(q: &Query) -> Probe {
        let ask = |l: &Late| {
            let n = if let Ask::Content { text, enc } = &l.ask { Some(needle(text, *enc)) } else { None };
            (l.clone(), n)
        };
        let asks: Vec<_> = q.late.iter().map(ask).collect();
        Probe { reads: asks.iter().any(|a| a.1.is_some()), asks, room: Room::new(ROOM) }
    }

    /// Whether a file passes all of them. One that can't be asked doesn't, with or without a `!`. Gives up once `stamp` moves on
    /// from `mine`.
    pub fn passes(&self, path: &[u8], stamp: &AtomicU64, mine: u64) -> bool {
        self.answer(path, Wanted(stamp, mine)).unwrap_or(false)
    }

    fn answer(&self, path: &[u8], wanted: Wanted) -> Option<bool> {
        if !wanted.still() {
            return None;
        }
        // About the name itself, which neither reads the file nor counts as an access.
        let st = fs::symlink_metadata(as_path(path)).ok()?;
        // The quick ones first.
        for (late, _) in &self.asks {
            let hit = match late.ask {
                Ask::Created { lo, hi } => (lo..=hi).contains(&born(&st)?),
                Ask::Accessed { lo, hi } => (lo..=hi).contains(&seconds(st.atime())),
                Ask::Content { .. } => continue,
            };
            if hit == late.not {
                return Some(false);
            }
        }
        if !self.reads {
            return Some(true);
        }
        // Folders, links, pipes and devices are never read.
        if !st.is_file() {
            return None;
        }
        let f = OpenOptions::new().read(true).custom_flags(OPEN).open(as_path(path)).ok()?;
        let now = f.metadata().ok()?;
        // It may have been replaced since.
        if !now.is_file() {
            return None;
        }
        let size = now.len() as usize;
        for (late, needle) in &self.asks {
            let Some(n) = needle else { continue };
            // An encoding is asked for to look at the bytes as they are.
            let plain = matches!(late.ask, Ask::Content { enc: Encoding::Auto, .. });
            let hit = if plain && is_document(path) {
                self.document_holds(&f, size, n, wanted)?
            } else if plain && is_pdf(path) {
                self.pdf_holds(&f, size, n, wanted)?
            } else {
                holds(&f, size, n, wanted)?
            };
            if hit == late.not {
                return Some(false);
            }
        }
        Some(true)
    }

    /// The same as `holds`, for a document that is packed.
    fn document_holds(&self, f: &File, size: usize, n: &Needle, wanted: Wanted) -> Option<bool> {
        let tail = size.min(ZIP_TAIL);
        let (at, len) = directory(&read_part(f, size - tail, tail)?, size)?;
        for p in text_parts(&read_part(f, at, len)?, size)? {
            if !wanted.still() {
                return None;
            }
            let from = part_data(p, &read_part(f, p.at, 30)?, size)?;
            // Both are within the engine's limits, so there is always room for one.
            let _lent = self.room.lend(p.packed + p.size);
            if n.found(&part_text(p, read_part(f, from, p.packed)?)?) {
                return Some(true);
            }
        }
        Some(false)
    }

    /// The same as `holds`, for a PDF file. One where some of the text can't be read is no better than one that can't be opened,
    /// unless the text was found in the rest.
    fn pdf_holds(&self, f: &File, size: usize, n: &Needle, wanted: Wanted) -> Option<bool> {
        if size == 0 || size > PDF_MAX_FILE {
            return None;
        }
        let _lent = self.room.lend(pdf_needs(size));
        // It may have waited for room.
        if !wanted.still() {
            return None;
        }
        let got = pdf_text(&read_part(f, 0, size)?, || !wanted.still())?;
        if n.found(&got.text) {
            return Some(true);
        }
        if got.whole { Some(false) } else { None }
    }

    /// Those of `rows` that pass, asked on all cores. Each comes with where it is.
    pub(crate) fn passing(&self, rows: &[(u32, Vec<u8>)], stamp: &AtomicU64, mine: u64) -> Vec<u32> {
        // One big file must not keep others waiting behind it.
        rows.par_iter().with_max_len(4).filter(|(_, path)| self.passes(path, stamp, mine)).map(|(r, _)| *r).collect()
    }
}

/// Nothing if the file ends before that.
fn read_part(f: &File, at: usize, len: usize) -> Option<Vec<u8>> {
    let mut b = vec![0; len];
    f.read_exact_at(&mut b, at as u64).ok()?;
    Some(b)
}

const BLOCK: usize = 1_048_576;

/// Whether the file has the text in it; nothing if it can't be read to its end or the search moved on.
fn holds(f: &File, size: usize, n: &Needle, wanted: Wanted) -> Option<bool> {
    // None of its characters exist in this encoding.
    if n.longest == 0 {
        return Some(false);
    }
    // Text across the edge of two blocks is found because the end of one is kept for the next.
    let mut b = vec![0; size.saturating_add(1).min(BLOCK) + n.longest];
    let (mut kept, mut at) = (0, 0);
    loop {
        if !wanted.still() {
            return None;
        }
        let got = f.read_at(&mut b[kept..], at).ok()?;
        if got == 0 {
            return Some(false);
        }
        at += got as u64;
        let end = kept + got;
        if n.found(&b[..end]) {
            return Some(true);
        }
        kept = end.min(n.longest - 1);
        b.copy_within(end - kept..end, 0);
    }
}

/// The rows worth asking the disk about, and whether some were left out because there were too many files to read.
pub(crate) fn candidates(ix: &Index, rows: Vec<u32>, q: &Query) -> (Vec<u32>, bool) {
    if !q.late.iter().any(|l| matches!(l.ask, Ask::Content { .. })) {
        return (rows, false);
    }
    // Only files have contents.
    let mut files = rows.into_iter().filter(|&r| !ix.is_dir(r as usize));
    let few = files.by_ref().take(MAX_READ).collect();
    (few, files.next().is_some())
}
