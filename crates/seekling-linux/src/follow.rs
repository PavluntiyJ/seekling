//! Keeps an index current. inotify says which folders something happened in, and those are listed again. So it doesn't matter
//! what happened there, how often, or in which order: only what is on the disk afterwards counts.

use crate::kernel::{NAMES, Notify, Report};
use crate::scan::{Dir, Found, PAGE, Rules, Walk, is_layers, join, list, name_in, names_in, path_of, real_path, scan};
use rayon::prelude::*;
use seekling_engine::{Builder, Change, F_DIR, F_REPARSE, Index, MAX_DEPTH, NONE, Row};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::time::Duration;

const CAME: u32 = libc::IN_CREATE | libc::IN_MOVED_TO;
/// Nobody knows what else happened.
const LOST: u32 = libc::IN_UNMOUNT | libc::IN_Q_OVERFLOW;

/// A watch on a folder above a root, and the name in it on the way there. When that comes or goes, the root is another one.
#[derive(Debug)]
struct Guard {
    wd: i32,
    name: Vec<u8>,
}

/// Has the names on the way to `roots` watched, links and missing ones too. Every folder above counts, since any of them can be
/// renamed or be missing.
fn guard(notify: Option<&Notify>, roots: &[Vec<u8>]) -> Vec<Guard> {
    let mut out = Vec::new();
    let Some(notify) = notify else { return out };
    for r in roots {
        let mut above = b"/".to_vec();
        for name in names_in(r) {
            if let Some(wd) = notify.guard(&above) {
                out.push(Guard { wd, name: name.to_vec() });
            }
            above = join(&above, name);
        }
    }
    out
}

/// The watches of one index.
#[derive(Debug)]
pub(crate) struct Eye {
    /// None while nothing is watched.
    pub notify: Option<Arc<Notify>>,
    /// The record of the folder that each watch is for.
    wds: HashMap<i32, u32>,
    guards: Vec<Guard>,
    /// Folders to list again, by record.
    dirty: HashSet<u32>,
    /// Folders that appeared, by the record of the folder they are in and their name. One with the name of an older one is
    /// another folder all the same.
    came: HashSet<(u32, Vec<u8>)>,
    /// Changes were missed, so everything has to be scanned again.
    pub lost: bool,
    next_rec: u32,
    /// The records of the folders that could not be watched.
    bare: HashSet<u32>,
}

/// A folder to look at again: the row it has now, and what is in it on the disk.
#[derive(Debug)]
pub(crate) struct Again {
    row: usize,
    dir: Dir,
    found: Found,
}

/// What has to change in the index, and the new folders, which nobody has looked into yet.
#[derive(Debug)]
pub(crate) struct News {
    pub changes: Vec<Change>,
    below: Vec<Dir>,
    walk: Walk,
    leaving: usize,
}

fn row_of(b: &Builder, i: usize, rec: u32, parent: u32) -> Row {
    Row { rec, seq: 0, parent, flags: b.flags[i], size: b.size[i], mtime: b.mtime[i], name: name_in(b, i).to_vec() }
}

impl Eye {
    pub fn none() -> Eye {
        Eye {
            notify: None,
            wds: HashMap::new(),
            guards: vec![],
            dirty: HashSet::new(),
            came: HashSet::new(),
            lost: false,
            next_rec: 16,
            bare: HashSet::new(),
        }
    }

    /// How many folders could not be watched.
    pub fn unwatched(&self) -> usize {
        self.bare.len()
    }

    #[cfg(test)]
    pub fn watched(&self) -> usize {
        self.wds.len()
    }

    /// Scans `roots` and watches them from then on, where and as far as `rules` say. Returns how many folders were refused too.
    pub fn start(&mut self, roots: &[Vec<u8>], rules: &Rules, stop: &AtomicBool) -> (Index, u64) {
        // What was watched before ends here.
        *self = Eye { notify: rules.notify.clone(), ..Eye::none() };
        let w = scan(roots, rules, stop);
        self.wds.extend(w.wds);
        self.bare.extend(w.bare);
        self.next_rec = w.next_rec;
        (w.all.finish(), w.denied)
    }

    /// Like `start` for folders as they were asked for, with their names watched too. Folders that are not there count as
    /// refused.
    pub fn look(&mut self, roots: &[Vec<u8>], rules: &Rules, stop: &AtomicBool) -> (Index, u64) {
        // Before the names are looked up, so that no change falls in between.
        let mut guards = guard(rules.notify.as_deref(), roots);
        let real: Vec<Vec<u8>> = roots.iter().filter_map(|r| real_path(r).ok()).collect();
        let missing = roots.len() - real.len();
        // A link can lead where other names count.
        guards.append(&mut guard(rules.notify.as_deref(), &real));
        let (ix, denied) = self.start(&real, rules, stop);
        self.guards = guards;
        (ix, denied + missing as u64)
    }

    /// Everything that was reported since the last time. True if there is something to bring up to date.
    pub fn catch(&mut self) -> bool {
        let got = self.notify.as_ref().map(|n| n.fetch()).unwrap_or_default();
        self.take(got)
    }

    /// Takes in what was reported. True if there is something to bring up to date.
    fn take(&mut self, got: Vec<Report>) -> bool {
        for r in got {
            if r.mask & LOST != 0 {
                self.lost = true;
                continue;
            }
            if r.mask & NAMES != 0 && self.guards.iter().any(|g| g.wd == r.wd && g.name == r.name) {
                self.lost = true;
            }
            let Some(&rec) = self.wds.get(&r.wd) else { continue };
            // The watch is gone, with its folder.
            if r.mask & libc::IN_IGNORED != 0 {
                self.wds.remove(&r.wd);
                continue;
            }
            // Without a name it is about the folder itself, which the folder above reports too.
            if r.name.is_empty() {
                continue;
            }
            self.dirty.insert(rec);
            if r.mask & libc::IN_ISDIR != 0 && r.mask & CAME != 0 {
                self.came.insert((rec, r.name));
            }
        }
        self.lost || !self.dirty.is_empty()
    }

    /// The folders that something happened in. From here to `Index::apply` nobody else may change the index.
    pub fn plan(&mut self, ix: &Index) -> Vec<Again> {
        // One that isn't found is gone in the meantime, or moved out of what is indexed.
        let rows = self.dirty.drain().filter_map(|rec| Some((rec, ix.find(rec)? as usize)));
        rows.map(|(rec, row)| Again { row, dir: Dir { path: path_of(ix, row), rec }, found: Found::default() }).collect()
    }

    /// Compares what was listed with the index.
    pub fn compare(&mut self, ix: &Index, again: Vec<Again>) -> News {
        // One that can't be read keeps what it had. If it is gone, the folder above says so.
        let again: Vec<Again> = again.into_iter().filter(|a| !a.found.denied).collect();
        // The rows in each of those folders, gathered in one pass over the index.
        let mut slot = vec![NONE; ix.len()];
        for (k, a) in again.iter().enumerate() {
            slot[a.row] = k as u32;
        }
        let mut kids: Vec<Vec<usize>> = vec![vec![]; again.len()];
        for i in 0..ix.len() {
            let up = ix.parent[i];
            if up != NONE && slot[up as usize] != NONE && !ix.is_dead(i) {
                kids[slot[up as usize] as usize].push(i);
            }
        }
        let mut changes = Vec::new();
        let mut walk = Walk::new(self.next_rec);
        let mut below = Vec::new();
        for (a, kids) in again.iter().zip(&kids) {
            let mut old: HashMap<&[u8], usize> = kids.iter().map(|&r| (ix.name(r), r)).collect();
            let rows = &a.found.rows;
            let mut enter = a.found.dirs.iter().copied().peekable();
            for i in 0..rows.len() {
                // They come in the order of the rows.
                let enters = enter.next_if_eq(&i).is_some();
                let mut row = row_of(rows, i, walk.next_rec, a.dir.rec);
                if let Some(r) = old.remove(&row.name[..]) {
                    let dir = row.flags & F_DIR != 0;
                    let another = dir != ix.is_dir(r) || (dir && self.came.contains(&(a.dir.rec, row.name.clone())));
                    if !another {
                        // The engine marks names outside ASCII by itself.
                        if ix.size[r] != row.size || ix.mtime[r] != row.mtime || (ix.flags[r] ^ row.flags) & F_REPARSE != 0 {
                            row.rec = ix.rec[r];
                            changes.push(Change::Set(vec![row]));
                        }
                        continue;
                    }
                    changes.push(Change::Gone(ix.rec[r]));
                }
                if walk.next_rec >= 0xFFFF_FFF0 {
                    continue;
                }
                walk.next_rec += 1;
                if enters {
                    let path = join(&a.dir.path, &row.name);
                    if !is_layers(&path) {
                        below.push(Dir { path, rec: row.rec });
                    }
                }
                changes.push(Change::Set(vec![row]));
            }
            // What the listing didn't have, in the order of the rows.
            changes.extend(kids.iter().filter(|&&r| old.contains_key(ix.name(r))).map(|&r| Change::Gone(ix.rec[r])));
        }
        self.came.clear();
        let leaving = self.leaving(ix, &changes);
        News { changes, below, walk, leaving }
    }

    /// How many watched folders are in what `changes` take away. Their watches are free again, or move along.
    fn leaving(&self, ix: &Index, changes: &[Change]) -> usize {
        let row_gone = |c: &Change| if let Change::Gone(rec) = c { ix.find(*rec).filter(|&r| ix.is_dir(r as usize)) } else { None };
        let gone: HashSet<u32> = changes.iter().filter_map(row_gone).collect();
        if gone.is_empty() {
            return 0;
        }
        let up = |&at: &u32| Some(ix.parent[at as usize]).filter(|&p| p != NONE);
        let leaves = |&&rec: &&u32| std::iter::successors(ix.find(rec), up).take(MAX_DEPTH).any(|at| gone.contains(&at));
        self.wds.values().filter(leaves).count()
    }

    /// Scans the new folders too, which again needs no index.
    pub fn fill(&mut self, n: &mut News, rules: &Rules, stop: &AtomicBool) {
        // Counted anew each time, since watches also end by themselves. A folder that moved needs room to be found again.
        rules.room.store(rules.most - (self.wds.len() - n.leaving) as i64, Relaxed);
        // Those of one depth together, so that each is followed as far down as a scan would go.
        let mut below: BTreeMap<usize, Vec<Dir>> = BTreeMap::new();
        for d in std::mem::take(&mut n.below) {
            below.entry(names_in(&d.path).count() + 1).or_default().push(d);
        }
        for (top, dirs) in below {
            n.walk.descend(dirs, top, rules, stop);
        }
        let all = &n.walk.all;
        n.changes.extend((0..all.len()).map(|i| Change::Set(vec![row_of(all, i, all.rec[i], all.parent[i])])));
        // A folder that moved keeps its watch, which now belongs to its new record.
        self.wds.extend(n.walk.wds.drain(..));
        self.bare.extend(n.walk.bare.drain(..));
        self.next_rec = n.walk.next_rec;
    }

    /// Lets go of the watches on folders that are no longer in the index, after changes were applied to it.
    pub fn tidy(&mut self, ix: &Index) {
        let notify = &self.notify;
        self.wds.retain(|&wd, &mut rec| {
            let stays = ix.find(rec).is_some();
            if !stays && let Some(n) = notify {
                n.forget(wd);
            }
            stays
        });
        self.bare.retain(|&rec| ix.find(rec).is_some());
    }
}

/// Lists them. This is the part that reads the disk, and it needs no index.
pub(crate) fn read_again(again: &mut [Again], rules: &Rules, stop: &AtomicBool) {
    again.par_iter_mut().with_max_len(8).for_each_init(|| vec![0; PAGE], |b, a| a.found = list(&a.dir, false, rules, stop, b));
}

/// Whether so much has come and gone that the index should be made anew. Rows are only marked as dead until then.
pub(crate) fn worn(ix: &Index) -> bool {
    ix.dead + (ix.len() - ix.base) > ix.live() / 4 + 8192
}

/// How long to rest after a scan that took this long before changes that were missed cause another one. Otherwise a disk that is
/// busy all the time would be scanned all the time.
pub(crate) fn rest(took: Duration) -> Duration {
    (took * 10).clamp(Duration::from_millis(500), Duration::from_secs(60))
}

/// How many folders may be watched: half of what the user has, since editors and file managers want some too.
pub(crate) fn allowance() -> i64 {
    let most = fs::read_to_string("/proc/sys/fs/inotify/max_user_watches").ok().and_then(|t| t.trim().parse().ok());
    most.unwrap_or(8192) / 2
}
