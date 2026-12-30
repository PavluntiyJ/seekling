//! Asks the disk what the index doesn't have: what is in a file, and when it was made or last read.

use crate::mft::read_at;
use crate::scan::{is_layers, is_link};
use crate::u32_at;
use crate::win32::*;
use seekling_engine::ntfs::unix_time;
use seekling_engine::*;
use std::fs::File;
use std::os::windows::fs::FileExt;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use windows_sys::Win32::Foundation::GENERIC_READ;
use windows_sys::Win32::Storage::FileSystem::*;

/// The most files whose contents one search reads.
pub const MAX_READ: usize = 100_000;

/// Whether `sf` may ask the disk about a path from an index, which may be somebody else's. A path on another computer makes
/// Windows sign in there as the user, so those wait for `network`. `far` has the drive letters that stand for servers. Only what
/// plainly starts with a drive or with `\\` is asked at all: after the `\\?\` that Windows is given, something like
/// `UNC\server\share` would reach a server too.
pub fn may_ask(path: &[u8], far: u32, network: bool) -> bool {
    // No name holds a `:`. It stands before a stream of the file.
    let has_stream = |rest: &[u8]| rest.contains(&b':');
    match path {
        // Ways to devices, such as pipes, which could keep the program waiting for ever.
        [b'\\', b'\\', b'.' | b'?', b'\\' | b'/', ..] => false,
        [b'\\', b'\\', rest @ ..] => network && !has_stream(rest),
        [c, b':', b'\\', rest @ ..] if c.is_ascii_alphabetic() && has_stream(rest) => false,
        [c, b':'] | [c, b':', b'\\', ..] if c.is_ascii_alphabetic() => network || far >> (c.to_ascii_lowercase() - b'a') & 1 == 0,
        _ => false,
    }
}

/// A query's late terms, ready for many files.
pub struct Probe {
    asks: Vec<(Late, Option<Needle>)>,
    pub reads: bool,
    room: Room,
}

/// Text files from before Unicode are in the code page of the system, and Cyrillic ones in 1251 wherever they are read.
pub(crate) fn needle(text: &[u8], enc: Encoding) -> Needle {
    let mut n = Needle::for_encoding(text, enc);
    if !matches!(enc, Encoding::Auto | Encoding::Ansi) || (enc == Encoding::Auto && text.is_ascii()) {
        return n;
    }
    let own = own_page();
    // Where the system uses UTF-8 for them, older files are mostly in the Western one.
    let more = match own {
        1251 => None,
        65001 => Some(1252),
        _ => Some(own),
    };
    for page in [Some(1251), more].into_iter().flatten() {
        // Of some letters only one case is there, such as `µ`.
        let both = |(low, up)| {
            let (low, up) = (in_page(page, low), in_page(page, up));
            Some((low.clone().or_else(|| up.clone())?, up.or(low)?))
        };
        let chars = both_cases(text).into_iter().map(both).collect();
        if let Some(chars) = chars {
            n.also(chars);
        }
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
        // An index made as administrator has what is in there.
        if !wanted.still() || is_layers(path) {
            return None;
        }
        // Only its attributes, which neither reads the file nor counts as an access.
        let h = open(path, FILE_READ_ATTRIBUTES, SHARE_ALL, BACKUP | ITSELF).ok()?;
        let basic = Basic::of(&h)?;
        let mut tag = Block::<8>::new();
        // The attributes and what kind of link it is, if it is one.
        let tag = info(&h, FileAttributeTagInfo, &mut tag).map_or(0, |()| u32_at(&tag.0, 4));
        drop(h);
        let within = |time, lo, hi| (lo..=hi).contains(&unix_time(time));
        // The quick ones first.
        for (late, _) in &self.asks {
            let hit = match late.ask {
                Ask::Created { lo, hi } => within(basic.made(), lo, hi),
                Ask::Accessed { lo, hi } => within(basic.read(), lo, hi),
                Ask::Content { .. } => continue,
            };
            if hit == late.not {
                return Some(false);
            }
        }
        if !self.reads {
            return Some(true);
        }
        if unread(basic.attrs(), tag) {
            return None;
        }
        let (f, size) = open_file(path, basic.attrs() & FILE_ATTRIBUTE_REPARSE_POINT != 0)?;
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
    fn document_holds(&self, h: &File, size: u64, n: &Needle, wanted: Wanted) -> Option<bool> {
        let size = size as usize;
        let tail = size.min(ZIP_TAIL);
        let (at, len) = directory(&read_part(h, size - tail, tail)?, size)?;
        for p in text_parts(&read_part(h, at, len)?, size)? {
            if !wanted.still() {
                return None;
            }
            let from = part_data(p, &read_part(h, p.at, 30)?, size)?;
            // Both are within the engine's limits, so there is always room for one.
            let _lent = self.room.lend(p.packed + p.size);
            if n.found(&part_text(p, read_part(h, from, p.packed)?)?) {
                return Some(true);
            }
        }
        Some(false)
    }

    /// The same as `holds`, for a PDF file. One where some of the text can't be read is no better than one that can't be opened,
    /// unless the text was found in the rest.
    fn pdf_holds(&self, h: &File, size: u64, n: &Needle, wanted: Wanted) -> Option<bool> {
        if size == 0 || size > PDF_MAX_FILE as u64 {
            return None;
        }
        let _lent = self.room.lend(pdf_needs(size as usize));
        // It may have waited for room.
        if !wanted.still() {
            return None;
        }
        let got = pdf_text(&read_part(h, 0, size as usize)?, || !wanted.still())?;
        if n.found(&got.text) {
            return Some(true);
        }
        if got.whole { Some(false) } else { None }
    }
}

/// What is never read: folders, files that are only in a cloud or on tape, since reading one would download it, and links. A link
/// can lead to any server, and Windows would sign in there as the user. What it leads to on this computer is a result of its own.
pub(crate) fn unread(attrs: u32, tag: u32) -> bool {
    let away = FILE_ATTRIBUTE_OFFLINE | FILE_ATTRIBUTE_RECALL_ON_OPEN | FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS;
    attrs & (FILE_ATTRIBUTE_DIRECTORY | away) != 0 || is_link(attrs, tag)
}

pub(crate) const BLOCK: usize = 1_048_576;

/// Opens a file to read it, and tells its size. Doesn't fetch what is stored elsewhere. A link may have taken the place of the file since
/// it was looked at, so it is opened as what it is. Only one that is stored in a way of its own, `by_driver`, such as in the folder of a
/// cloud, has to be read through the driver for that.
fn open_file(path: &[u8], by_driver: bool) -> Option<(File, u64)> {
    let how = if by_driver { 0 } else { ITSELF };
    let h = open(path, GENERIC_READ, SHARE_ALL, how | FILE_FLAG_OPEN_NO_RECALL | FILE_FLAG_SEQUENTIAL_SCAN).ok()?;
    let b = Basic::of(&h)?;
    if !by_driver && b.attrs() & (FILE_ATTRIBUTE_REPARSE_POINT | FILE_ATTRIBUTE_DIRECTORY) != 0 {
        return None;
    }
    let size = b.size();
    Some((h, size))
}

fn read_part(h: &File, at: usize, len: usize) -> Option<Vec<u8>> {
    let mut b = vec![0; len];
    read_at(h, at as u64, &mut b)?;
    Some(b)
}

/// Whether the file has the text in it; nothing if it can't be read to its end.
fn holds(h: &File, size: u64, n: &Needle, wanted: Wanted) -> Option<bool> {
    // None of its characters exist in this encoding.
    if n.longest == 0 {
        return Some(false);
    }
    // Text across the edge of two blocks is found because the end of one is kept for the next.
    let mut b = vec![0; size.saturating_add(1).min(BLOCK as u64) as usize + n.longest];
    let (mut kept, mut at) = (0, 0);
    loop {
        if !wanted.still() {
            return None;
        }
        let got = h.seek_read(&mut b[kept..], at).ok()?;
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
