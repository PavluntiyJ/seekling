//! Keeps an index of a drive without a journal current from what the system reports while the program runs: paths that
//! something happened to, in order. Only what is on the disk afterwards counts, so each path is looked up once, whatever was
//! reported about it. The exception is a folder that moved: Windows names the folder and nothing below it.

use crate::digest::{NumMap, digest};
use crate::index::*;
use crate::ntfs;
use crate::text::{lossy_owned, u32_at};
use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};

pub const ADDED: u32 = 1;
pub const REMOVED: u32 = 2;
pub const OLD_NAME: u32 = 4;
pub const NEW_NAME: u32 = 5;

/// `path` is what comes after `X:\`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Event {
    pub kind: u32,
    pub path: String,
}

/// Reads the buffer that ReadDirectoryChangesW fills. An entry that makes no sense ends it, since nothing after it can be found.
pub fn reported(d: &[u8]) -> Vec<Event> {
    let mut out = Vec::new();
    let mut rest = d;
    while rest.len() >= 12 {
        let (next, len) = (u32_at(rest, 0) as usize, u32_at(rest, 8) as usize);
        if len > rest.len() - 12 {
            break;
        }
        if let Some(name) = ntfs::name_utf8(rest, 12, len) {
            out.push(Event { kind: u32_at(rest, 4), path: lossy_owned(name) });
        }
        if next < 12 {
            break;
        }
        rest = rest.get(next..).unwrap_or_default();
    }
    out
}

/// What a batch of events comes down to.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Trace {
    /// Old and new paths of what may be folders, each as it was called at that moment. No new path: it left the drive, or went
    /// to the recycle bin, together with what is in it.
    pub moves: Vec<(String, String)>,
    /// What to look up, by the names it has after all the moves. Folders come before what is in them.
    pub touched: Vec<String>,
}

/// How a path was found on the disk.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fact {
    Gone,
    /// There, or perhaps there, but nothing can be learned about it.
    Unknown,
    /// What a `link` leads to is not indexed.
    Here {
        flags: u8,
        size: u64,
        mtime: u32,
        link: bool,
    },
}

/// The folder part of a relative path, empty at the top, and the last name in it.
fn split(path: &str) -> (&str, &str) {
    path.rsplit_once('\\').unwrap_or(("", path))
}

/// The folders above `path`, from the nearest one up.
fn above(path: &str) -> impl Iterator<Item = &str> {
    std::iter::successors(Some(split(path).0), |p| Some(split(p).0)).take_while(|p| !p.is_empty())
}

/// Adds every folder above `path`.
fn add_above(set: &mut HashSet<String>, path: &str) {
    for up in above(path) {
        if !set.insert(up.to_owned()) {
            break;
        }
    }
}

/// Paths that something happened to, and the folders they are in.
#[derive(Default)]
struct Paths {
    touched: HashSet<String>,
    around: HashSet<String>,
}

impl Paths {
    fn add(&mut self, path: &str) {
        add_above(&mut self.around, path);
        self.touched.insert(path.to_owned());
    }

    /// Gives the paths below folder `from` the names they have below `to`.
    fn carry(&mut self, from: &str, to: &str) {
        if !self.around.contains(from) {
            return;
        }
        let below: Vec<String> = self.touched.extract_if(|p| p.strip_prefix(from).is_some_and(|rest| rest.starts_with('\\'))).collect();
        for p in below {
            self.add(&format!("{to}{}", &p[from.len()..]));
        }
    }
}

pub fn trace(events: &[Event]) -> Trace {
    let mut moves: Vec<(String, String)> = Vec::new();
    let mut paths = Paths::default();
    // The folders of what was removed.
    let mut emptied = HashSet::new();
    // Whether the event before this one was a removal that may be the first half of a move.
    let mut lost = false;
    let mut old = "";
    for Event { kind, path } in events.iter().filter(|e| !e.path.is_empty()) {
        let half = std::mem::take(&mut lost);
        match *kind {
            OLD_NAME => old = path,
            NEW_NAME => {
                let from = std::mem::take(&mut old);
                if !from.is_empty() && from != path {
                    paths.carry(from, path);
                    moves.push((from.to_owned(), path.clone()));
                }
            }
            REMOVED => {
                // Deleting a folder reports what is in it first. If nothing was, it may have moved to another folder, which
                // Windows reports as removed here and, right after that, added there. When something else comes in between,
                // the folder counts as gone here and as new there, which only takes longer.
                lost = !emptied.contains(path);
                // Whatever has this path afterwards is another folder.
                moves.push((path.clone(), String::new()));
                add_above(&mut emptied, path);
            }
            ADDED if half => {
                if let Some((from, to)) = moves.last_mut()
                    && from != path
                    && split(from).1 == split(path).1
                {
                    to.clone_from(path);
                    paths.carry(from, path);
                }
            }
            _ => {}
        }
        paths.add(path);
    }
    let mut touched: Vec<String> = paths.touched.into_iter().collect();
    touched.sort_unstable_by(|a, b| a.len().cmp(&b.len()).then_with(|| a.cmp(b)));
    Trace { moves, touched }
}

/// With this many paths, one pass over the index costs less than looking each of them up.
const MANY: usize = 32;

/// What is remembered while the rows of many paths are looked up. It holds until the index changes.
struct Finder<'a> {
    /// Folders by path, and `NONE` for those that aren't there.
    known: HashMap<&'a str, u32>,
    /// With many paths: rows by folder and name, gathered in one pass. `Index::child` takes long for a name that thousands of
    /// files have.
    kids: Option<NumMap<u64, u32>>,
}

fn kid_key(up: u32, name: &[u8]) -> u64 {
    digest(name, up.into())
}

impl<'a> Finder<'a> {
    /// Prepares for looking up `paths`. With `folders` it is mostly folders that are looked for, so what else is in them isn't
    /// gathered.
    fn new(ix: &Index, paths: &[&'a str], folders: bool) -> Finder<'a> {
        let mut f = Finder { known: HashMap::new(), kids: None };
        if paths.len() < MANY {
            return f;
        }
        let mut all: HashSet<&'a str> = HashSet::new();
        for p in paths {
            for up in above(p) {
                if !all.insert(up) {
                    break;
                }
            }
        }
        let also = if folders { paths } else { &[] };
        let names: HashSet<u64> = all.iter().chain(also).map(|p| kid_key(0, split(p).1.as_bytes())).collect();
        let mut kids = NumMap::default();
        for i in 0..ix.len() {
            // A file can be where a folder moves to, and has to go then.
            if !ix.is_dead(i) && (folders || ix.is_dir(i)) && names.contains(&kid_key(0, ix.name(i))) {
                kids.insert(kid_key(ix.parent[i], ix.name(i)), i as u32);
            }
        }
        f.kids = Some(kids);
        if folders {
            return f;
        }
        let mut mark = vec![false; ix.len()];
        for r in all.iter().map(|p| f.folder(ix, p)).chain([ix.root()]).collect::<Vec<_>>() {
            if r != NONE {
                mark[r as usize] = true;
            }
        }
        if let Some(kids) = &mut f.kids {
            for i in 0..ix.len() {
                let up = ix.parent[i];
                if up != NONE && mark[up as usize] && !ix.is_dead(i) {
                    kids.insert(kid_key(up, ix.name(i)), i as u32);
                }
            }
        }
        f
    }

    fn child(&self, ix: &Index, up: u32, name: &str) -> Option<u32> {
        let name = name.as_bytes();
        let Some(kids) = &self.kids else { return ix.child(up, name) };
        let &r = kids.get(&kid_key(up, name))?;
        if ix.parent[r as usize] == up && ix.name(r as usize) == name {
            return Some(r);
        }
        // Two names with one hash.
        ix.child(up, name)
    }

    /// The row of a relative path.
    fn row(&mut self, ix: &Index, path: &'a str) -> Option<u32> {
        let (up, name) = split(path);
        let up = self.folder(ix, up);
        if path.is_empty() || up == NONE { Some(up).filter(|&r| r != NONE) } else { self.child(ix, up, name) }
    }

    /// The row of a folder, or `NONE`.
    fn folder(&mut self, ix: &Index, path: &'a str) -> u32 {
        // Down from the deepest folder that is known, so that a long path needs no deep recursion.
        let mut todo = Vec::new();
        let mut at = path;
        let mut row = loop {
            if at.is_empty() {
                break ix.root();
            }
            if let Some(&r) = self.known.get(at) {
                break r;
            }
            todo.push(at);
            at = split(at).0;
        };
        while let Some(p) = todo.pop() {
            if row != NONE {
                row = self.child(ix, row, split(p).1).filter(|&r| ix.is_dir(r as usize)).unwrap_or(NONE);
            }
            self.known.insert(p, row);
        }
        row
    }
}

/// The first record number that no row has or had.
fn next_rec(ix: &Index) -> Option<u32> {
    let top = ix.rec.iter().copied().filter(|&r| r != NONE).max().unwrap_or(0).max(15);
    after(top)
}

fn after(rec: u32) -> Option<u32> {
    (rec < 0xFFFF_FFF0).then_some(rec + 1)
}

/// Whether the path or a folder above it is in the set.
fn touches(set: &HashSet<&str>, path: &str) -> bool {
    !path.is_empty() && !set.is_empty() && (set.contains(path) || above(path).any(|p| set.contains(p)))
}

impl Index {
    /// The live row called `name` in a folder. Names are found in the name order, exactly as they are written.
    pub fn child(&self, up: u32, name: &[u8]) -> Option<u32> {
        let rows = self.order[self.first_named(name)..].iter().copied();
        rows.take_while(|&r| cmp_fold(self.name(r as usize), name) == Ordering::Equal).find(|&r| {
            let i = r as usize;
            self.parent[i] == up && !self.is_dead(i) && self.name(i) == name
        })
    }

    /// Moves folders, with everything in them, and drops those that left. Files need no move: they are looked up under both
    /// names. Folders that have nothing to do with each other go in one batch, since each batch is a pass over the index.
    pub fn move_folders(&mut self, moves: &[(String, String)]) -> Vec<u32> {
        let mut hits = Vec::new();
        if moves.is_empty() {
            return hits;
        }
        let mut batch = Vec::new();
        // The paths in the batch, and the folders above them.
        let mut busy: HashSet<&str> = HashSet::new();
        let mut over: HashSet<&str> = HashSet::new();
        let ends: Vec<&str> = moves.iter().flat_map(|m| [&m.0[..], &m.1[..]]).filter(|p| !p.is_empty()).collect();
        let mut known = Finder::new(self, &ends, true);
        for (from, to) in moves.iter().map(|m| (&m.0[..], &m.1[..])) {
            if !batch.is_empty() && [from, to].iter().any(|p| touches(&busy, p) || over.contains(p)) {
                hits.append(&mut self.apply(&batch));
                batch.clear();
                busy.clear();
                over.clear();
                known = Finder::new(self, &ends, true);
            }
            let Some(row) = known.row(self, from) else { continue };
            let i = row as usize;
            if !self.is_dir(i) || self.parent[i] == NONE {
                continue;
            }
            let mut up = NONE;
            if !to.is_empty() {
                if let Some(there) = known.row(self, to).filter(|&r| r != row) {
                    batch.push(Change::Gone(self.rec[there as usize]));
                }
                // Under a name that no row can have it is as good as gone.
                let (folder, name) = split(to);
                if usable_name(name.as_bytes()) {
                    up = known.folder(self, folder);
                }
                busy.insert(to);
                over.extend(above(to));
            }
            // Without a folder for it, either it left, or that folder is new too and will be listed with everything in it.
            batch.push(if up == NONE {
                Change::Gone(self.rec[i])
            } else {
                Change::Set(vec![Row {
                    rec: self.rec[i],
                    seq: self.seq[i],
                    parent: self.rec[up as usize],
                    flags: self.flags[i],
                    size: self.size[i],
                    mtime: self.mtime[i],
                    name: split(to).1.into(),
                }])
            });
            busy.insert(from);
            over.extend(above(from));
        }
        hits.append(&mut self.apply(&batch));
        hits
    }

    /// Brings rows in line with what was found on the disk for `touched`, which has folders before what is in them. Returns
    /// the rows that changed and the folders that are new here, whose contents are not known yet.
    pub fn settle_paths(&mut self, touched: &[String], facts: &[Fact]) -> (Vec<u32>, Vec<String>) {
        let mut batch = Vec::new();
        let mut news = Vec::new();
        let mut fresh: HashSet<&str> = HashSet::new();
        let paths: Vec<&str> = touched.iter().map(|p| &p[..]).collect();
        let mut known = Finder::new(self, &paths, false);
        let mut next = next_rec(self);
        for (&path, fact) in paths.iter().zip(facts) {
            if path.is_empty() || touches(&fresh, path) {
                continue;
            }
            let row = known.row(self, path).map(|r| r as usize);
            let &Fact::Here { flags, size, mtime, link } = fact else {
                if let (Fact::Gone, Some(i)) = (fact, row) {
                    batch.push(Change::Gone(self.rec[i]));
                }
                continue;
            };
            let (above, name) = split(path);
            let set = |rec, seq, parent| Change::Set(vec![Row { rec, seq, parent, flags, size, mtime, name: name.into() }]);
            if let Some(i) = row {
                if self.is_dir(i) == (flags & F_DIR != 0) && self.parent[i] != NONE {
                    batch.push(set(self.rec[i], self.seq[i], self.rec[self.parent[i] as usize]));
                    continue;
                }
                batch.push(Change::Gone(self.rec[i]));
            }
            let up = known.folder(self, above);
            let Some(rec) = next.filter(|_| up != NONE && usable_name(name.as_bytes())) else { continue };
            batch.push(set(rec, 0, self.rec[up as usize]));
            next = after(rec);
            if flags & F_DIR != 0 && !link {
                fresh.insert(path);
                news.push(path.to_owned());
            }
        }
        (self.apply(&batch), news)
    }

    /// Puts the contents of a new folder in, as a scan of it listed them: folders before what is in them, under a root that
    /// stands for the folder.
    pub fn graft(&mut self, path: &str, found: &Builder) -> Vec<u32> {
        let at = Finder::new(self, &[], true).folder(self, path);
        let Some(mut next) = next_rec(self).filter(|_| at != NONE) else { return vec![] };
        if next as usize + found.len() >= 0xFFFF_FFF0 {
            return vec![];
        }
        let mut recs: NumMap<u32, u32> = NumMap::default();
        recs.insert(ROOT_REC, self.rec[at as usize]);
        let mut batch = Vec::new();
        for i in 0..found.len() {
            if found.rec[i] == ROOT_REC || found.rec[i] == NONE {
                continue;
            }
            let Some(&parent) = recs.get(&found.parent[i]) else { continue };
            let (flags, size, mtime) = (found.flags[i], found.size[i], found.mtime[i]);
            batch.push(Change::Set(vec![Row { rec: next, seq: 0, parent, flags, size, mtime, name: found.name(i).to_vec() }]));
            if flags & F_DIR != 0 {
                recs.insert(found.rec[i], next);
            }
            next += 1;
        }
        self.apply(&batch)
    }
}
