//! Decoders for what NTFS hands out: change journal records and raw file records. Both are read as hostile input. A record
//! that doesn't add up is skipped and counted, never trusted.

use crate::digest::NumMap;
use crate::index::{Builder, F_DIR, F_HIDDEN, F_REPARSE, F_SYSTEM, ROOT_REC, Row, dot_name};
use crate::text::{push_wtf8, u16_at, u32_at, u64_at};

pub const R_DELETE: u32 = 0x0000_0200;
/// Records below 16 are NTFS's own files, except the root directory.
const FIRST_USER: u32 = 16;
/// The part of a file reference that is the record number. The rest is the sequence number.
const REC_MASK: u64 = 0xFFFF_FFFF_FFFF;

/// One journal record. Records read without elevation carry no name, so none is kept.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Usn {
    pub rec: u32,
    pub seq: u16,
    pub parent: u32,
    pub reason: u32,
}

/// The record number in a file reference, unless it is too high for the index.
fn record(reference: u64) -> Option<u32> {
    u32::try_from(reference & REC_MASK).ok().filter(|&r| r != u32::MAX)
}

/// Whether a file with this record can be in the index.
fn is_user(rec: u32) -> bool {
    rec >= FIRST_USER || rec == ROOT_REC
}

/// Seconds since 1970 from a FILETIME, held to what 32 bits can say.
pub fn unix_time(ft: u64) -> u32 {
    u32::try_from((ft / 10_000_000).saturating_sub(11_644_473_600)).unwrap_or(u32::MAX)
}

pub fn flags_of(attrs: u32) -> u8 {
    [(0x10, F_DIR), (0x2, F_HIDDEN), (0x4, F_SYSTEM), (0x400, F_REPARSE)].iter().filter(|a| attrs & a.0 != 0).fold(0, |f, a| f | a.1)
}

/// Decodes a UTF-16 name to UTF-8. Unpaired surrogates survive as WTF-8. A name holding a zero is refused, because zero ends
/// names in the index.
pub fn name_utf8(d: &[u8], at: usize, bytes: usize) -> Option<Vec<u8>> {
    let (units, odd) = d.get(at..at.checked_add(bytes)?)?.as_chunks::<2>();
    if units.is_empty() || !odd.is_empty() || units.contains(&[0, 0]) {
        return None;
    }
    let mut out = Vec::with_capacity(units.len());
    // ASCII names are most of them.
    if units.iter().all(|u| u[1] == 0 && u[0] < 128) {
        out.extend(units.iter().map(|u| u[0]));
    } else {
        push_wtf8(&mut out, units.iter().map(|u| u16::from_le_bytes(*u)));
    }
    Some(out)
}

/// Splits one journal buffer, which starts with the next USN. Returns the records and how many were malformed; a bad length
/// ends the buffer, because nothing after it can be located.
pub fn usn_records(d: &[u8]) -> (Vec<Usn>, usize) {
    let mut out = Vec::new();
    let mut bad = 0;
    let mut rest = d.get(8..).unwrap_or_default();
    while rest.len() >= 8 {
        let len = u32_at(rest, 0) as usize;
        if len < 8 || !len.is_multiple_of(8) || len > rest.len() {
            return (out, bad + 1);
        }
        let (r, next) = rest.split_at(len);
        rest = next;
        match usn_record(r) {
            Some(u) => out.push(u),
            None => bad += 1,
        }
    }
    (out, bad)
}

fn usn_record(r: &[u8]) -> Option<Usn> {
    // Version 3 has 128-bit file numbers, so its later fields sit 16 bytes further on.
    let shift = match u16_at(r, 4) {
        2 => 0,
        3 => 16,
        _ => return None,
    };
    if r.len() < 60 + shift || (shift != 0 && (u64_at(r, 16) != 0 || u64_at(r, 32) != 0)) {
        return None;
    }
    let id = u64_at(r, 8);
    Some(Usn { rec: record(id)?, seq: (id >> 48) as u16, parent: record(u64_at(r, 16 + shift / 2))?, reason: u32_at(r, 40 + shift) })
}

/// A file the journal mentions, with the folder of its latest record.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Touched {
    pub rec: u32,
    pub seq: u16,
    pub parent: u32,
    pub gone: bool,
}

/// Reduces records to one line per file. Only its last state matters: the rest is looked up.
pub fn touched(recs: &[Usn]) -> Vec<Touched> {
    let mut out: Vec<Touched> = Vec::new();
    let mut at: NumMap<u32, usize> = NumMap::default();
    for r in recs.iter().filter(|r| r.rec >= FIRST_USER && is_user(r.parent)) {
        let t = Touched { rec: r.rec, seq: r.seq, parent: r.parent, gone: r.reason & R_DELETE != 0 };
        match at.get(&r.rec) {
            Some(&i) => out[i] = t,
            None => {
                at.insert(r.rec, out.len());
                out.push(t);
            }
        }
    }
    out
}

/// What a file record says about the file, apart from its names.
#[derive(Clone, Copy, Debug)]
struct Base {
    seq: u16,
    flags: u8,
    size: u64,
    mtime: u32,
}

/// Collects rows from raw MFT records.
#[derive(Debug, Default)]
pub struct Mft {
    pub rows: Builder,
    /// Names and sizes found in extension records, waiting for their base record.
    late_names: Vec<Row>,
    late_size: NumMap<u32, u64>,
    /// Base records whose names are all in extension records.
    nameless: NumMap<u32, Base>,
    pub bad: usize,
}

/// Whether the record starts with `FILE`, as those of files do.
fn is_file(r: &[u8]) -> bool {
    r.len() >= 512 && r.starts_with(b"FILE")
}

/// Undoes the sector check NTFS writes over the last two bytes of each 512-byte sector.
fn unfix(r: &mut [u8]) -> bool {
    let (at, n) = (u16_at(r, 4) as usize, u16_at(r, 6) as usize);
    if n < 2 || (n - 1) * 512 != r.len() || at < 42 || at + n * 2 > 510 {
        return false;
    }
    for i in 1..n {
        let end = i * 512 - 2;
        if r[end..end + 2] != r[at..at + 2] {
            return false;
        }
        r.copy_within(at + i * 2..at + i * 2 + 2, end);
    }
    true
}

/// The attributes of a file record, or nothing if its header makes no sense.
fn attributes(r: &[u8]) -> Option<&[u8]> {
    let (at, used) = (u16_at(r, 20) as usize, u32_at(r, 24) as usize);
    if at < 42 || used > r.len() { None } else { r.get(at..used) }
}

/// Takes the next attribute from the front. Nothing at the end, and an error if its length makes no sense.
fn next_attribute<'a>(rest: &mut &'a [u8]) -> Result<Option<(u32, &'a [u8])>, ()> {
    if rest.len() < 8 || u32_at(rest, 0) == 0xFFFF_FFFF {
        return Ok(None);
    }
    let (kind, len) = (u32_at(rest, 0), u32_at(rest, 4) as usize);
    if len < 24 || !len.is_multiple_of(8) || len > rest.len() {
        return Err(());
    }
    let (a, next) = rest.split_at(len);
    *rest = next;
    Ok(Some((kind, a)))
}

impl Mft {
    pub fn new() -> Mft {
        Mft::default()
    }

    /// Reads one file record. `label` names the root directory.
    pub fn add(&mut self, rec: u32, r: &mut [u8], label: &str) {
        if !is_file(r) || u16_at(r, 22) & 1 == 0 {
            return;
        }
        if !unfix(r) {
            self.bad += 1;
            return;
        }
        let r = &*r;
        let extension = u64_at(r, 32) & REC_MASK != 0;
        let Some(owner) = (if extension { record(u64_at(r, 32)) } else { Some(rec) }) else { return };
        if !is_user(owner) {
            return;
        }
        let Some(mut rest) = attributes(r) else {
            self.bad += 1;
            return;
        };
        let (mut attrs, mut mtime, mut size) = (0, 0, None);
        let mut names = Vec::new();
        loop {
            let (kind, a) = match next_attribute(&mut rest) {
                Ok(Some(next)) => next,
                Ok(None) => break,
                Err(()) => {
                    self.bad += 1;
                    break;
                }
            };
            // Data with a name is not what the file holds.
            let data = kind == 0x80 && a[9] == 0;
            if a[8] != 0 {
                if data && a.len() >= 64 && u64_at(a, 16) == 0 {
                    size = Some(u64_at(a, 48));
                }
                continue;
            }
            let (len, from) = (u32_at(a, 16) as usize, u16_at(a, 20) as usize);
            let Some(v) = a.get(from..from + len) else {
                self.bad += 1;
                continue;
            };
            if kind == 0x10 && len >= 36 {
                mtime = unix_time(u64_at(v, 8));
                attrs = u32_at(v, 32);
            } else if kind == 0x30 && len >= 68 && v[65] != 2 {
                match (record(u64_at(v, 0)), name_utf8(v, 66, usize::from(v[64]) * 2)) {
                    (Some(up), Some(name)) => names.push((up, name)),
                    _ => self.bad += 1,
                }
            } else if data {
                size = Some(len as u64);
            }
        }
        let seq = u16_at(r, 16);
        let dir = u16_at(r, 22) & 2 != 0;
        let flags = flags_of(attrs) & !F_DIR | if dir { F_DIR } else { 0 };
        if owner == ROOT_REC {
            if !extension {
                let _ = self.rows.add(rec, seq, rec, flags | F_DIR, 0, mtime, label.as_bytes());
            }
            return;
        }
        if extension && let Some(size) = size {
            self.late_size.insert(owner, size);
        }
        let size = size.unwrap_or(0);
        if !extension && names.is_empty() {
            self.nameless.insert(rec, Base { seq, flags, size, mtime });
        }
        for (up, name) in names.into_iter().filter(|n| is_user(n.0)) {
            // Only a damaged record holds these, and an index with them would not load again.
            if dot_name(&name) {
                self.bad += 1;
            } else if extension {
                self.late_names.push(Row { rec: owner, seq: 0, parent: up, flags: 0, size: 0, mtime: 0, name });
            } else {
                let _ = self.rows.add(rec, seq, up, flags, size, mtime, &name);
            }
        }
    }

    /// Fills in what extension records said and returns every row.
    pub fn finish(self) -> Builder {
        let Mft { mut rows, late_names, late_size, nameless, .. } = self;
        if late_names.is_empty() && late_size.is_empty() {
            return rows;
        }
        // A row of each file that has more names.
        let mut known: NumMap<u32, Option<usize>> = late_names.iter().map(|r| (r.rec, None)).collect();
        for i in 0..rows.len() {
            if rows.size[i] == 0
                && let Some(&size) = late_size.get(&rows.rec[i])
            {
                rows.size[i] = size;
            }
            if let Some(at) = known.get_mut(&rows.rec[i]) {
                *at = Some(i);
            }
        }
        for r in late_names {
            let b = match known.get(&r.rec) {
                Some(&Some(i)) => Base { seq: rows.seq[i], flags: rows.flags[i], size: rows.size[i], mtime: rows.mtime[i] },
                _ => {
                    let Some(&b) = nameless.get(&r.rec) else { continue };
                    Base { size: if b.size == 0 { late_size.get(&r.rec).copied().unwrap_or(0) } else { b.size }, ..b }
                }
            };
            let _ = rows.add(r.rec, b.seq, r.parent, b.flags, b.size, b.mtime, &r.name);
        }
        rows
    }
}

/// More clusters than any NTFS volume has, and few enough that sums and byte counts fit in 64 bits.
pub const MAX_CLUSTERS: u64 = 0x100_0000_0000;

/// Decodes the cluster runs of a non-resident attribute into (first cluster, clusters) pairs.
pub fn runs(d: &[u8]) -> Option<Vec<(u64, u64)>> {
    let mut out = Vec::new();
    let mut at = 0;
    let mut lcn = 0i64;
    let number = |b: &[u8]| b.iter().rev().fold(0u64, |v, &c| v << 8 | u64::from(c));
    // A zero ends them. Without one some are missing.
    loop {
        let sizes = *d.get(at)?;
        if sizes == 0 {
            break;
        }
        let (nl, no) = (usize::from(sizes & 15), usize::from(sizes >> 4));
        at += 1;
        if !(1..=6).contains(&nl) || !(1..=7).contains(&no) {
            return None;
        }
        let (len, off) = d.get(at..at + nl + no)?.split_at(nl);
        at += nl + no;
        let len = number(len);
        // How far this one is from the one before, which can be backwards.
        let unused = 64 - no * 8;
        lcn += (number(off) << unused).cast_signed() >> unused;
        let first = u64::try_from(lcn).ok()?;
        if first > MAX_CLUSTERS || !(1..=MAX_CLUSTERS).contains(&len) {
            return None;
        }
        out.push((first, len));
    }
    Some(out)
}

/// Finds the cluster runs of the MFT in its own first record.
pub fn mft_runs(r: &mut [u8]) -> Option<Vec<(u64, u64)>> {
    if !is_file(r) || !unfix(r) {
        return None;
    }
    let mut rest = attributes(r)?;
    while let Ok(Some((kind, a))) = next_attribute(&mut rest) {
        if kind == 0x80 && a[8] != 0 && a[9] == 0 {
            // The header of a non-resident attribute takes 64 bytes; a shorter one may end the record.
            if a.len() < 64 {
                return None;
            }
            let from = u16_at(a, 32) as usize;
            return if (64..a.len()).contains(&from) { runs(&a[from..]) } else { None };
        }
    }
    None
}
