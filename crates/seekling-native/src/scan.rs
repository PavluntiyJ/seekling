//! Indexes a volume or a folder by listing its folders on all cores, without elevation. Each file's NTFS record number is noted,
//! so that later changes can come from the change journal.

use crate::journal::position;
use crate::volume::Volume;
use crate::win32::*;
use crate::{u32_at, u64_at};
use rayon::prelude::*;
use seekling_engine::ntfs::{flags_of, name_utf8, unix_time};
use seekling_engine::{Builder, F_DIR, F_REPARSE, Index, MAX_DEPTH, NONE, ROOT_REC};
use std::collections::HashSet;
use std::fs::File;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use windows_sys::Win32::Foundation::ERROR_NO_MORE_FILES;
use windows_sys::Win32::Storage::FileSystem::*;

/// A folder to list. `follow` opens what a reparse point stands for, and not the reparse point itself.
#[derive(Debug)]
pub(crate) struct Dir {
    pub path: Vec<u8>,
    pub rec: u32,
    pub follow: bool,
}

/// What tells one folder from another: its volume and its number there.
pub(crate) type Id = (u64, u128);

/// The rows of one folder, which of them to descend into, and which folder the listing was of.
#[derive(Default)]
pub(crate) struct Found {
    pub rows: Builder,
    pub dirs: Vec<usize>,
    pub denied: bool,
    pub id: Option<Id>,
}

/// The volume and the 128-bit id in a FileIdInfo buffer. An id of all zeros or all ones says nothing.
pub(crate) fn known_id(b: &[u8; 24]) -> Option<Id> {
    let id = u128::from(u64_at(b, 16)) << 64 | u128::from(u64_at(b, 8));
    (id != 0 && id != u128::MAX).then(|| (u64_at(b, 0), id))
}

/// Which folder an open handle is. Listings can't say: where names differ only by case, both names may open the same folder.
fn identity(h: &File) -> Option<Id> {
    let mut b = Block::<24>::new();
    info(h, FileIdInfo, &mut b).ok()?;
    known_id(&b.0)
}

/// Whether a UTF-16 name is `.` or `..`.
pub(crate) fn dots(name: &[u8]) -> bool {
    matches!(name, b".\0" | b".\0.\0")
}

/// Junctions and symbolic links lead elsewhere, maybe in circles. Cloud folders don't. A reparse point that doesn't say what it
/// is counts as a link.
pub(crate) fn is_link(attrs: u32, tag: u32) -> bool {
    attrs & FILE_ATTRIBUTE_REPARSE_POINT != 0 && (tag == 0 || tag & 0x2000_0000 != 0)
}

/// How much of a listing is fetched at a time.
pub(crate) type Page = Block<65536>;

pub(crate) fn list(dir: &Dir, real: bool, b: &mut Page) -> Found {
    let mut f = Found::default();
    // A folder that has become a junction since it was listed must not be followed.
    let how = if dir.follow { BACKUP } else { BACKUP | ITSELF };
    let Ok(h) = open(&dir.path, SYNCHRONIZE | FILE_LIST_DIRECTORY, SHARE_ALL, how) else {
        f.denied = true;
        return f;
    };
    // Scans with record numbers go by those, and have no time for another call.
    if !real {
        f.id = identity(&h);
    }
    let more = |e: &std::io::Error| code(e) != ERROR_NO_MORE_FILES;
    // The older FileIdBoth classes also fetch short names, which took 27 seconds for the 39,000 files of WinSxS\Manifests. They
    // are for file systems that know nothing else.
    let mut got = info(&h, FileIdExtdDirectoryRestartInfo, b);
    // Where the reparse tag, file id and name are in a record.
    let (mut next_class, mut places) = (FileIdExtdDirectoryInfo, (68, 72, 88));
    if got.as_ref().is_err_and(more) {
        got = info(&h, FileIdBothDirectoryRestartInfo, b);
        (next_class, places) = (FileIdBothDirectoryInfo, (64, 96, 104));
    }
    while got.is_ok() {
        let mut rest = &b.0[..];
        while rest.len() >= places.2 {
            if !f.add(rest, places, dir.rec, real) {
                break;
            }
            match u32_at(rest, 0) as usize {
                0 => break,
                next => rest = rest.get(next..).unwrap_or_default(),
            }
        }
        got = info(&h, next_class, b);
    }
    // Any other end means that part of the folder is missing here.
    f.denied = got.is_err_and(|e| more(&e));
    f
}

impl Found {
    /// Adds the first record of a listing. Says false once the folder is too big for an index, which cuts it off.
    fn add(&mut self, r: &[u8], (tag_at, id_at, name_at): (usize, usize, usize), up: u32, real: bool) -> bool {
        let attrs = u32_at(r, 56);
        let len = u32_at(r, 60) as usize;
        let id = u64_at(r, id_at);
        let rec = if real { id & 0xFFFF_FFFF_FFFF } else { 0 };
        let raw = r.get(name_at..name_at + len).unwrap_or_default();
        if dots(raw) || rec >= u32::MAX.into() {
            return true;
        }
        let Some(name) = name_utf8(raw, 0, raw.len()) else { return true };
        let is_dir = attrs & FILE_ATTRIBUTE_DIRECTORY != 0;
        let size = if is_dir { 0 } else { u64_at(r, 40) };
        if !self.rows.add(rec as u32, (id >> 48) as u16, up, flags_of(attrs), size, unix_time(u64_at(r, 24)), &name) {
            return false;
        }
        if is_dir && !is_link(attrs, u32_at(r, tag_at)) {
            self.dirs.push(self.rows.len() - 1);
        }
        true
    }
}

/// Whether a path such as `C:\ProgramData` is where Windows keeps the layers of its containers, such as those of Windows Sandbox:
/// copies of its own files. Each folder opened below it was measured to leave a handle open in Windows itself until it
/// restarts, so it is listed but not entered: see ARCHITECTURE.md. What is below it counts too.
pub(crate) fn is_layers(path: &[u8]) -> bool {
    const LAYERS: &[u8] = br"programdata\microsoft\windows\containers\layers";
    let path = path.strip_prefix(br"\\?\").unwrap_or(path);
    let [_, b':', b'\\' | b'/', rest @ ..] = path else { return false };
    let same = |(&a, &b): (&u8, &u8)| a.eq_ignore_ascii_case(&b) || (a == b'/' && b == b'\\');
    rest.len() >= LAYERS.len() && rest.iter().zip(LAYERS).all(same) && matches!(rest.get(LAYERS.len()), None | Some(b'\\' | b'/'))
}

/// What a scan has gathered so far.
pub(crate) struct Walk {
    pub all: Builder,
    denied: u64,
    pub next_rec: u32,
    /// Windows can show one folder at two levels of its own path, so none is entered twice. Record numbers in `entered` tell
    /// folders apart; without them it takes the ids in `seen`.
    entered: HashSet<u32>,
    seen: HashSet<Id>,
}

impl Walk {
    pub fn new(label: &str) -> Walk {
        let mut all = Builder::new();
        let _ = all.add(ROOT_REC, 5, ROOT_REC, F_DIR, 0, 0, label.as_bytes());
        Walk { all, denied: 0, next_rec: 16, entered: HashSet::from([ROOT_REC]), seen: HashSet::new() }
    }

    /// Adds the listing of `dir` and puts its folders into `below`. Returns false when the index is full.
    pub fn gather(&mut self, dir: &Dir, mut found: Found, real: bool, below: &mut Vec<Dir>) -> bool {
        self.denied += u64::from(found.denied);
        // Another name of a folder that is here already.
        if found.id.is_some_and(|id| !self.seen.insert(id)) {
            return true;
        }
        // The limits of `Builder::add`, with a little to spare so that `next_rec` can't run out either.
        let rows = found.rows.len();
        let limit = 0xFFFF_FFF0;
        if self.next_rec as usize + rows >= limit
            || self.all.len() + rows >= limit
            || self.all.names.len() + found.rows.names.len() >= u32::MAX as usize
        {
            return false;
        }
        if !real {
            for rec in &mut found.rows.rec {
                *rec = self.next_rec;
                self.next_rec += 1;
            }
        }
        for k in found.dirs {
            if real && !self.entered.insert(found.rows.rec[k]) {
                found.rows.rec[k] = NONE;
                continue;
            }
            let name = &found.rows.names[found.rows.off[k] as usize..found.rows.off[k + 1] as usize - 1];
            let slash: &[u8] = if dir.path.ends_with(b"\\") { b"" } else { b"\\" };
            let path = [&dir.path, slash, name].concat();
            if is_layers(&path) {
                continue;
            }
            // Links aren't in `dirs`, so a reparse point here is something like a cloud folder.
            below.push(Dir { path, rec: found.rows.rec[k], follow: found.rows.flags[k] & F_REPARSE != 0 });
        }
        self.all.join(&found.rows);
        true
    }
}

/// How many folders are listed before their rows are joined, so that a wide level isn't held twice.
pub(crate) const SLICE: usize = 4096;

/// Scans a folder and all below it on all cores, one level at a time. `real` keeps NTFS record numbers; otherwise rows are
/// numbered as they come. Returns the rows and how many folders were refused. Once `stop` is set it returns early with whatever
/// it has.
pub fn scan(root: &str, label: &str, real: bool, stop: &AtomicBool) -> (Builder, u64) {
    let mut w = Walk::new(label);
    // Somebody may have added it, or something changed in there.
    if is_layers(root.as_bytes()) {
        return (w.all, 1);
    }
    // The root may be a junction or a `subst` drive, so it is followed.
    let mut level = vec![Dir { path: root.into(), rec: ROOT_REC, follow: true }];
    // How deep the folders in `level` are, counted as `depths` in the engine does: the root is 1. What is in a folder at the
    // depth limit would only be dropped again.
    for _ in 1..MAX_DEPTH {
        let mut below = Vec::new();
        for dirs in level.chunks(SLICE) {
            let one = |b: &mut Box<Page>, d: &Dir| if stop.load(Relaxed) { Found::default() } else { list(d, real, b) };
            let found: Vec<Found> = dirs.par_iter().map_init(|| Box::new(Page::new()), one).collect();
            let room = dirs.iter().zip(found).all(|(dir, found)| w.gather(dir, found, real, &mut below));
            if !room || stop.load(Relaxed) {
                return (w.all, w.denied);
            }
        }
        level = below;
        if level.is_empty() {
            break;
        }
    }
    (w.all, w.denied)
}

/// Indexes a volume without elevation. The journal position is taken first, so whatever changes during the scan is replayed
/// afterwards. The result is incomplete if `stop` was set.
pub fn build(v: &Volume, stop: &AtomicBool) -> (Index, u64) {
    let start = if v.ntfs { position(&v.label) } else { None };
    let (rows, denied) = scan(&format!("{}\\", v.label), &v.label, start.is_some(), stop);
    let mut ix = rows.finish();
    ix.serial = v.serial;
    if let Some(j) = start {
        ix.journal = j.id;
        ix.next_usn = j.next;
    }
    (ix, denied)
}
