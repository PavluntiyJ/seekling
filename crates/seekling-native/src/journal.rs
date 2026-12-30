//! The change journal of an NTFS volume. Reading it needs no elevation.

use crate::volume::is_drive;
use crate::win32::*;
use crate::{u32_at, u64_at};
use seekling_engine::ntfs::{Touched, Usn, flags_of, name_utf8, touched, unix_time, usn_records};
use seekling_engine::{Change, Index, Row};
use std::fs::File;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use windows_sys::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_INVALID_PARAMETER, ERROR_PATH_NOT_FOUND};
use windows_sys::Win32::Storage::FileSystem::{FILE_ATTRIBUTE_DIRECTORY, FILE_TRAVERSE, FileNameInfo, SYNCHRONIZE};
use windows_sys::Win32::System::Ioctl::{FSCTL_QUERY_USN_JOURNAL, FSCTL_READ_UNPRIVILEGED_USN_JOURNAL};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Journal {
    pub id: u64,
    pub first: u64,
    pub next: u64,
}

/// Opens a volume for journal reads only, which needs no elevation.
pub fn open_journal(label: &str) -> Option<File> {
    if is_drive(label) { open_drive(label, SYNCHRONIZE | FILE_TRAVERSE, BACKUP).ok() } else { None }
}

pub fn journal(h: &File) -> Option<Journal> {
    let mut b = Block::<80>::new();
    let got = ioctl(h, FSCTL_QUERY_USN_JOURNAL, &[], &mut b).ok()?;
    (got >= 56).then(|| Journal { id: u64_at(&b.0, 0), first: u64_at(&b.0, 8), next: u64_at(&b.0, 16) })
}

/// Where the journal of a drive is now.
pub(crate) fn position(label: &str) -> Option<Journal> {
    journal(&open_journal(label)?)
}

pub enum Changes {
    None,
    Some {
        recs: Vec<Usn>,
        next: u64,
    },
    /// The journal was reset, replaced, or no longer reaches back to `from`: rebuild.
    Lost,
}

/// Whether an index made at (`id`, `from`) can still be brought up to date by this journal.
pub fn continues(j: Journal, id: u64, from: u64) -> bool {
    j.id == id && (j.first..=j.next).contains(&from)
}

/// Reads journal records from `from` on, at most about 4 MB at a time.
pub fn changes(h: &File, id: u64, from: u64) -> Changes {
    let Some(j) = journal(h) else { return Changes::Lost };
    if !continues(j, id, from) {
        return Changes::Lost;
    }
    if j.next == from {
        return Changes::None;
    }
    let mut recs = Vec::new();
    let mut at = from;
    let mut out = Box::new(Block::<65536>::new());
    for _ in 0..64 {
        // READ_USN_JOURNAL_DATA_V1: all reasons, without waiting, records of the versions 2 and 3.
        let mut ask = [0; 48];
        ask[..8].copy_from_slice(&at.to_le_bytes());
        ask[8..12].fill(0xFF);
        ask[32..40].copy_from_slice(&id.to_le_bytes());
        (ask[40], ask[42]) = (2, 3);
        let Ok(got @ 8..) = ioctl(h, FSCTL_READ_UNPRIVILEGED_USN_JOURNAL, &ask, &mut out) else { return Changes::Lost };
        let next = u64_at(&out.0, 0);
        recs.append(&mut usn_records(&out.0[..got]).0);
        if next < at {
            return Changes::Lost;
        }
        // Without progress the same call would be made forever.
        if next == at {
            break;
        }
        at = next;
        if at >= j.next {
            break;
        }
    }
    if at == from { Changes::None } else { Changes::Some { recs, next: at } }
}

/// The last part of the path in a FileNameInfo buffer: a length in bytes, then UTF-16.
pub(crate) fn last_part(b: &[u8]) -> Option<Vec<u8>> {
    let len = u32_at(b, 0) as usize;
    let (units, []) = b.get(4..4 + len)?.as_chunks::<2>() else { return None };
    let from = units.iter().rposition(|u| *u == [b'\\', 0]).map_or(0, |k| k + 1);
    name_utf8(b, 4 + from * 2, len - from * 2)
}

/// The current names, size and date of a file, by its record number. `b` is scratch space, reused from one lookup to the next.
fn resolve(h: &File, t: &Touched, b: &mut Block<65536>) -> Option<Change> {
    let f = match open_id(h, u64::from(t.rec) | u64::from(t.seq) << 48) {
        Ok(f) => f,
        Err(e) => {
            // Not there any more, as opposed to there but closed to this user.
            let gone = matches!(code(&e), ERROR_INVALID_PARAMETER | ERROR_FILE_NOT_FOUND | ERROR_PATH_NOT_FOUND);
            return gone.then_some(Change::Gone(t.rec));
        }
    };
    let basic = Basic::of(&f)?;
    let dir = basic.attrs() & FILE_ATTRIBUTE_DIRECTORY != 0;
    let row = |parent, name| Row {
        rec: t.rec,
        seq: t.seq,
        parent,
        flags: flags_of(basic.attrs()),
        size: if dir { 0 } else { basic.size() },
        mtime: unix_time(basic.changed()),
        name,
    };
    if dir {
        // The path from the volume root. A folder has one name, so its last part will do.
        info(&f, FileNameInfo, b).ok()?;
        return Some(Change::Set(vec![row(t.parent, last_part(&b.0)?)]));
    }
    let links = hard_links(&f, b).filter(|b| b.len() >= 8)?;
    let n = u32_at(links, 4);
    if n == 0 {
        // Deleted, but still open in some program.
        return Some(Change::Gone(t.rec));
    }
    let mut rows = Vec::new();
    let mut rest = &links[8..];
    for _ in 0..n {
        if rest.len() < 20 {
            break;
        }
        let next = u32_at(rest, 0) as usize;
        let up = u64_at(rest, 8) & 0xFFFF_FFFF_FFFF;
        let len = u32_at(rest, 16) as usize * 2;
        if up < u32::MAX.into()
            && let Some(name) = name_utf8(rest, 20, len)
        {
            rows.push(row(up as u32, name));
        }
        if next == 0 {
            break;
        }
        rest = rest.get(next..).unwrap_or_default();
    }
    if rows.is_empty() { None } else { Some(Change::Set(rows)) }
}

/// Looks up what changed. This is the slow part, and it needs no index. Once `stop` is set the result is incomplete and must
/// not be used.
pub fn look(h: &File, recs: &[Usn], stop: &AtomicBool) -> Vec<Change> {
    let mut b = Box::new(Block::new());
    let touched = touched(recs);
    let wanted = touched.iter().take_while(|_| !stop.load(Relaxed));
    let change = |t: &Touched| {
        if t.gone { Change::Gone(t.rec) } else { resolve(h, t, &mut b).unwrap_or(Change::Taken { rec: t.rec, seq: t.seq }) }
    };
    wanted.map(change).collect()
}

/// Applies everything the journal has. Returns false when the index must be rebuilt.
pub fn catch_up(ix: &mut Index, h: &File) -> bool {
    loop {
        match changes(h, ix.journal, ix.next_usn) {
            Changes::None => return true,
            Changes::Lost => return false,
            Changes::Some { recs, next } => {
                ix.apply(&look(h, &recs, &AtomicBool::new(false)));
                ix.next_usn = next;
            }
        }
    }
}
