//! Reads a folder tree into an index.
//!
//! The root of the index is `\`, and the engine puts `\` between names as it does for Windows. So `path:`, `infolder:` and the
//! like work the same, and only `path_of` knows that the separator is really `/`.

use crate::as_path;
use crate::kernel::{Notify, facts, next_entries};
use crate::mounts::Mount;
use rayon::prelude::*;
use seekling_engine::{Builder, F_DIR, F_HIDDEN, F_REPARSE, Index, MAX_DEPTH, NONE, ROOT_REC, dot_name};
use std::collections::{HashMap, HashSet};
use std::ffi::CStr;
use std::fs::{self, File, OpenOptions};
use std::io;
use std::os::fd::AsRawFd;
use std::os::unix::ffi::OsStringExt;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering::Relaxed};

/// What the root is called in the index. No Windows index has such a root.
const ROOT: &[u8] = b"\\";

/// A folder to list, by its real path.
#[derive(Debug)]
pub(crate) struct Dir {
    pub path: Vec<u8>,
    pub rec: u32,
}

/// The rows of one folder, which of them to descend into, and which folder it was: its device and inode. `wd` is the number of
/// its watch, if it has one.
#[derive(Debug, Default)]
pub(crate) struct Found {
    pub rows: Builder,
    pub dirs: Vec<usize>,
    pub denied: bool,
    pub id: Option<(u64, u64)>,
    pub wd: Option<i32>,
}

/// What a scan needs to know: the mounts it doesn't enter, where to have folders watched, if anywhere, how many may be at all,
/// and how many more in this scan.
#[derive(Debug)]
pub struct Rules {
    skip: HashSet<Vec<u8>>,
    pub(crate) notify: Option<Arc<Notify>>,
    pub(crate) most: i64,
    pub(crate) room: AtomicI64,
}

impl Rules {
    pub(crate) fn new(mounted: &[Mount], notify: Option<Arc<Notify>>, most: i64) -> Rules {
        let skip = mounted.iter().filter(|m| !m.local()).map(|m| m.at.clone()).collect();
        Rules { skip, notify, most, room: AtomicI64::new(most) }
    }

    /// For a scan that nothing follows.
    pub fn once(mounted: &[Mount]) -> Rules {
        Rules::new(mounted, None, 0)
    }
}

pub(crate) fn seconds(t: i64) -> u32 {
    t.clamp(0, u32::MAX.into()) as u32
}

/// The path of `name` in the folder `dir`.
pub(crate) fn join(dir: &[u8], name: &[u8]) -> Vec<u8> {
    let slash: &[u8] = if dir.ends_with(b"/") { b"" } else { b"/" };
    [dir, slash, name].concat()
}

/// Where Windows keeps the layers of its containers. Opening folders there costs Windows memory until it restarts (see
/// ARCHITECTURE.md). Linux has no such trouble, but nobody looks for those files either, so no scan enters them.
const LAYERS: &[u8] = b"/programdata/microsoft/windows/containers/layers";

pub(crate) fn is_layers(path: &[u8]) -> bool {
    path.len() >= LAYERS.len() && path[path.len() - LAYERS.len()..].eq_ignore_ascii_case(LAYERS)
}

/// Opens a folder, but not through a link unless `follow` says so.
fn open_dir(path: &[u8], follow: bool) -> io::Result<File> {
    let how = if follow { libc::O_DIRECTORY } else { libc::O_DIRECTORY | libc::O_NOFOLLOW };
    OpenOptions::new().read(true).custom_flags(how).open(as_path(path))
}

/// How much of a listing is fetched at a time.
pub(crate) const PAGE: usize = 65536;

/// Lists one folder. `fresh` has it watched too; one that is listed again already is.
pub(crate) fn list(dir: &Dir, fresh: bool, rules: &Rules, stop: &AtomicBool, b: &mut [u8]) -> Found {
    let mut f = Found::default();
    if stop.load(Relaxed) {
        return f;
    }
    // Before it is read, so that no change falls in between.
    if fresh
        && let Some(n) = &rules.notify
        && rules.room.fetch_sub(1, Relaxed) > 0
    {
        f.wd = n.watch(&dir.path);
        // A folder that can't be watched leaves the room to another one.
        if f.wd.is_none() {
            rules.room.fetch_add(1, Relaxed);
        }
    }
    f.denied = f.read(dir, rules, b).is_err();
    f
}

impl Found {
    fn read(&mut self, dir: &Dir, rules: &Rules, b: &mut [u8]) -> io::Result<()> {
        // Not through a link, in case the folder was replaced by one since it was listed.
        let h = open_dir(&dir.path, false)?;
        let own = h.metadata()?;
        self.id = Some((own.dev(), own.ino()));
        loop {
            let got = next_entries(&h, b)?;
            if got == 0 {
                return Ok(());
            }
            let mut rest = &b[..got];
            // A record is an inode, an offset, its own length, a type, and a name that ends in a zero.
            while rest.len() >= 20 {
                let size = usize::from(u16::from_ne_bytes([rest[16], rest[17]]));
                let Some(name) = rest.get(19..size) else { break };
                let Ok(name) = CStr::from_bytes_until_nul(name) else { break };
                self.add(&h, dir, rules, rest[18], name)?;
                rest = &rest[size..];
            }
        }
    }

    /// Adds one name. Fails once the folder is too big for an index, which cuts it off.
    fn add(&mut self, h: &File, dir: &Dir, rules: &Rules, kind: u8, name: &CStr) -> io::Result<()> {
        let nm = name.to_bytes();
        if nm.is_empty() || dot_name(nm) {
            return Ok(());
        }
        let may_be_dir = matches!(kind, libc::DT_DIR | libc::DT_UNKNOWN);
        let left_out = may_be_dir && !rules.skip.is_empty() && rules.skip.contains(&join(&dir.path, nm));
        // Even to ask about the top folder of a server that is away can take minutes.
        let known = if left_out { None } else { facts(h, name) };
        let (is_dir, is_link) = match known {
            Some(k) => (k.kind == libc::S_IFDIR, k.kind == libc::S_IFLNK),
            None => (kind == libc::DT_DIR, kind == libc::DT_LNK),
        };
        let mut flags = if is_dir {
            F_DIR
        } else if is_link {
            F_REPARSE
        } else {
            0
        };
        if nm[0] == b'.' {
            flags |= F_HIDDEN;
        }
        let size = known.filter(|k| k.kind == libc::S_IFREG).map_or(0, |k| k.size);
        if !self.rows.add(0, 0, dir.rec, flags, size, known.map_or(0, |k| seconds(k.mtime)), nm) {
            return Err(io::ErrorKind::FileTooLarge.into());
        }
        if is_dir && !left_out {
            self.dirs.push(self.rows.len() - 1);
        }
        Ok(())
    }
}

/// What a scan has gathered so far.
#[derive(Debug)]
pub struct Walk {
    pub all: Builder,
    /// How many folders could not be read to their end.
    pub denied: u64,
    pub(crate) next_rec: u32,
    /// Bind mounts show one folder in two places, maybe one inside itself, so none is entered twice.
    seen: HashSet<(u64, u64)>,
    /// The watches, each with the record of its folder, and the records of the folders that have none.
    pub(crate) wds: Vec<(i32, u32)>,
    pub(crate) bare: Vec<u32>,
}

/// How many folders are listed before their rows are joined, so that a wide level isn't held twice.
const SLICE: usize = 4096;

impl Walk {
    pub(crate) fn new(next_rec: u32) -> Walk {
        Walk { all: Builder::new(), denied: 0, next_rec, seen: HashSet::new(), wds: vec![], bare: vec![] }
    }

    /// Adds the listing of `dir` and puts its folders into `below`. Returns false when the index is full.
    fn gather(&mut self, dir: &Dir, mut found: Found, below: &mut Vec<Dir>) -> bool {
        self.denied += u64::from(found.denied);
        if found.id.is_some_and(|id| !self.seen.insert(id)) {
            return true;
        }
        // One that can't be read has nothing to follow, and is counted as refused already.
        if let Some(wd) = found.wd {
            self.wds.push((wd, dir.rec));
        } else if !found.denied {
            self.bare.push(dir.rec);
        }
        let rows = found.rows.len();
        let limit = 0xFFFF_FFF0;
        if self.next_rec as usize + rows >= limit
            || self.all.len() + rows >= limit
            || self.all.names.len() + found.rows.names.len() >= u32::MAX as usize
        {
            return false;
        }
        for rec in &mut found.rows.rec {
            *rec = self.next_rec;
            self.next_rec += 1;
        }
        for k in found.dirs {
            let path = join(&dir.path, name_in(&found.rows, k));
            if !is_layers(&path) {
                below.push(Dir { path, rec: found.rows.rec[k] });
            }
        }
        self.all.join(&found.rows);
        true
    }

    /// Lists the folders in `level` and everything below them on all cores, one level at a time. `top` is how deep they are,
    /// counted as `depths` in the engine does: the root is 1.
    pub(crate) fn descend(&mut self, mut level: Vec<Dir>, top: usize, rules: &Rules, stop: &AtomicBool) {
        // What is in a folder at the depth limit would only be dropped again.
        for _ in top..MAX_DEPTH {
            if level.is_empty() {
                return;
            }
            let mut below = Vec::new();
            for dirs in level.chunks(SLICE) {
                if stop.load(Relaxed) {
                    return;
                }
                let one = |b: &mut Vec<u8>, d: &Dir| list(d, true, rules, stop, b);
                let found: Vec<Found> = dirs.par_iter().with_max_len(8).map_init(|| vec![0; PAGE], one).collect();
                for (dir, found) in dirs.iter().zip(found) {
                    if !self.gather(dir, found, &mut below) {
                        self.denied += 1;
                        return;
                    }
                }
            }
            level = below;
        }
    }
}

/// The name of a row that was gathered.
pub(crate) fn name_in(b: &Builder, i: usize) -> &[u8] {
    &b.names[b.off[i] as usize..b.off[i + 1] as usize - 1]
}

/// The names in an absolute path without `.`, `..` or links, such as `real_path` gives.
pub(crate) fn names_in(path: &[u8]) -> impl Iterator<Item = &[u8]> {
    path.split(|&c| c == b'/').filter(|n| !n.is_empty())
}

/// The real absolute path of a folder, with links followed. This is what the kernel calls the folder once it is open.
pub fn real_path(path: &[u8]) -> io::Result<Vec<u8>> {
    let h = open_dir(path, true)?;
    Ok(fs::read_link(format!("/proc/self/fd/{}", h.as_raw_fd()))?.into_os_string().into_vec())
}

/// Whether `path` is the folder `top` or in it.
fn within(path: &[u8], top: &[u8]) -> bool {
    top == b"/" || path.strip_prefix(top).is_some_and(|rest| rest.is_empty() || rest[0] == b'/')
}

/// The folders that are in no other one of them, once each.
pub(crate) fn outermost(roots: &[Vec<u8>]) -> Vec<&[u8]> {
    let inner = |i: usize| (0..roots.len()).any(|k| i != k && within(&roots[i], &roots[k]) && (k < i || roots[i] != roots[k]));
    (0..roots.len()).filter(|&i| !inner(i)).map(|i| &roots[i][..]).collect()
}

/// Scans folders into the rows of one index. Once `stop` is set it returns early with whatever it has. `roots` are absolute paths
/// without links. The folders above them get rows too, so that every path is whole.
pub fn scan(roots: &[Vec<u8>], rules: &Rules, stop: &AtomicBool) -> Walk {
    let mut w = Walk::new(16);
    let _ = w.all.add(ROOT_REC, 0, ROOT_REC, F_DIR, 0, 0, ROOT);
    let mut known: HashMap<Vec<u8>, u32> = HashMap::new();
    for r in outermost(roots) {
        let mut up = ROOT_REC;
        let mut depth = 1;
        let mut top = b"/".to_vec();
        for n in names_in(r) {
            top = join(&top, n);
            depth += 1;
            if let Some(&rec) = known.get(&top) {
                up = rec;
                continue;
            }
            let when = fs::symlink_metadata(as_path(&top)).map_or(0, |m| seconds(m.mtime()));
            // Somebody chose this folder, so neither it nor what is in it counts as hidden for its own name.
            let _ = w.all.add(w.next_rec, 0, up, F_DIR, 0, when, n);
            up = w.next_rec;
            known.insert(top.clone(), up);
            w.next_rec += 1;
        }
        w.descend(vec![Dir { path: top, rec: up }], depth, rules, stop);
    }
    w
}

/// The real path of row `i`, byte for byte. An index from Windows keeps its own separators.
pub fn path_of(ix: &Index, i: usize) -> Vec<u8> {
    let mut out = Vec::new();
    let root = ix.root();
    if root == NONE || ix.name(root as usize) != ROOT {
        ix.path_into(i, &mut out);
        return out;
    }
    let mut chain = Vec::with_capacity(16);
    let mut at = i as u32;
    while at != root && at != NONE && chain.len() < MAX_DEPTH {
        chain.push(at as usize);
        at = ix.parent[at as usize];
    }
    if chain.is_empty() {
        return b"/".to_vec();
    }
    for &row in chain.iter().rev() {
        out.push(b'/');
        out.extend_from_slice(ix.name(row));
    }
    out
}
