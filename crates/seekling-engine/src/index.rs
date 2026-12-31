//! A compact, columnar index of one volume.
//!
//! Entry `i` is row `i` of every column. Names sit in one blob in row order, each followed by a zero byte, so a substring scan
//! never matches across two names. The first `base` rows are sorted by file record number, which makes record lookup a binary
//! search with no extra table. Rows added later live after `base` and are found through `late`.

use crate::digest::NumMap;
use crate::text::{has_wide, lossy_owned};
use std::cmp::Ordering;

pub const NONE: u32 = u32::MAX;
pub const F_DIR: u8 = 1;
pub const F_HIDDEN: u8 = 2;
pub const F_SYSTEM: u8 = 4;
pub const F_REPARSE: u8 = 8;
pub const F_DEAD: u8 = 16;
pub const F_WIDE: u8 = 32;
/// Longest parent chain followed; corrupt or cyclic input stops here.
pub const MAX_DEPTH: usize = 512;
/// NTFS keeps the root directory in file record 5; other sources use the same number.
pub const ROOT_REC: u32 = 5;

#[derive(Clone, Debug)]
pub struct Index {
    pub names: Vec<u8>,
    pub off: Vec<u32>,
    pub parent: Vec<u32>,
    pub rec: Vec<u32>,
    pub seq: Vec<u16>,
    pub size: Vec<u64>,
    pub mtime: Vec<u32>,
    pub flags: Vec<u8>,
    /// Every live row in name order. Rows that died since the last `compact` are still here.
    pub order: Vec<u32>,
    pub base: usize,
    pub dead: usize,
    pub late: NumMap<u32, u32>,
    /// An older late row of the same record (hard links), by row.
    pub late_prev: NumMap<u32, u32>,
    pub serial: u64,
    pub journal: u64,
    pub next_usn: u64,
}

/// One file name on disk. A hard-linked file has one row per name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub rec: u32,
    pub seq: u16,
    pub parent: u32,
    pub flags: u8,
    pub size: u64,
    pub mtime: u32,
    pub name: Vec<u8>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Change {
    /// The whole file is gone.
    Gone(u32),
    /// Another file has the record now, and nothing more can be learned about it, such as when this user may not open it.
    /// Whatever had the record before is gone.
    Taken { rec: u32, seq: u16 },
    /// Everything known about one file now: a row per name. It replaces what was there.
    Set(Vec<Row>),
}

impl Change {
    /// The record it is about. An empty `Set` is about none.
    fn rec(&self) -> Option<u32> {
        match self {
            Change::Gone(rec) | Change::Taken { rec, .. } => Some(*rec),
            Change::Set(rows) => rows.first().map(|r| r.rec),
        }
    }
}

impl Default for Index {
    fn default() -> Self {
        Index::new()
    }
}

/// The folders that got a new row in a batch, and that row.
type Moved = NumMap<u32, u32>;

impl Index {
    pub fn new() -> Index {
        Index {
            names: vec![],
            off: vec![0],
            parent: vec![],
            rec: vec![],
            seq: vec![],
            size: vec![],
            mtime: vec![],
            flags: vec![],
            order: vec![],
            base: 0,
            dead: 0,
            late: NumMap::default(),
            late_prev: NumMap::default(),
            serial: 0,
            journal: 0,
            next_usn: 0,
        }
    }

    pub fn len(&self) -> usize {
        self.rec.len()
    }
    pub fn is_empty(&self) -> bool {
        self.rec.is_empty()
    }
    pub fn live(&self) -> usize {
        self.rec.len() - self.dead
    }
    #[inline]
    pub fn name(&self, i: usize) -> &[u8] {
        &self.names[self.off[i] as usize..self.off[i + 1] as usize - 1]
    }
    #[inline]
    pub fn is_dir(&self, i: usize) -> bool {
        self.flags[i] & F_DIR != 0
    }
    #[inline]
    pub fn is_dead(&self, i: usize) -> bool {
        self.flags[i] & F_DEAD != 0
    }

    /// Bytes held by the columns.
    pub fn bytes(&self) -> usize {
        self.names.len() + self.off.len() * 4 + self.len() * 23 + self.order.len() * 4
    }

    /// Appends the path of row `i` to `out`.
    pub fn path_into(&self, i: usize, out: &mut Vec<u8>) {
        let mut chain = [0u32; MAX_DEPTH];
        let mut n = 0;
        let mut at = i as u32;
        while at != NONE && n < MAX_DEPTH {
            chain[n] = at;
            n += 1;
            at = self.parent[at as usize];
        }
        for k in (0..n).rev() {
            let name = self.name(chain[k] as usize);
            out.extend_from_slice(name);
            if k > 0 && name.last() != Some(&b'\\') {
                out.push(b'\\');
            }
        }
    }

    pub fn path(&self, i: usize) -> String {
        let mut out = Vec::new();
        self.path_into(i, &mut out);
        lossy_owned(out)
    }

    /// Whether row `i` hangs from a root. A row whose parent was never seen does not.
    pub fn rooted(&self, i: usize) -> bool {
        let mut at = i as u32;
        for _ in 0..MAX_DEPTH {
            let up = self.parent[at as usize];
            if up == NONE {
                return at == self.root();
            }
            at = up;
        }
        false
    }

    /// The volume's root row, or `NONE` in an empty index.
    pub fn root(&self) -> u32 {
        self.find(ROOT_REC).unwrap_or(NONE)
    }

    /// First base row of `rec`, or `base` if there is none.
    fn lower_bound(&self, rec: u32) -> usize {
        self.rec[..self.base].partition_point(|&r| r < rec)
    }

    /// The live rows of a file record, newest first.
    fn each_row_of(&self, rec: u32) -> impl Iterator<Item = u32> + '_ {
        let late = std::iter::successors(self.late.get(&rec).copied(), |i| self.late_prev.get(i).copied());
        let from = self.lower_bound(rec);
        let base = (from..self.base).take_while(move |&i| self.rec[i] == rec).map(|i| i as u32);
        late.chain(base).filter(|&i| !self.is_dead(i as usize))
    }

    /// The live rows of a file record, newest first.
    pub fn rows_of(&self, rec: u32) -> Vec<u32> {
        self.each_row_of(rec).collect()
    }

    pub fn find(&self, rec: u32) -> Option<u32> {
        self.each_row_of(rec).next()
    }

    /// The live row of a folder.
    pub(crate) fn folder(&self, rec: u32) -> Option<u32> {
        self.each_row_of(rec).find(|&i| self.is_dir(i as usize))
    }

    /// Where the names that are not before `name` begin in the name order.
    pub(crate) fn first_named(&self, name: &[u8]) -> usize {
        self.order.partition_point(|&r| cmp_fold(self.name(r as usize), name) == Ordering::Less)
    }
}

/// "." and ".." stand for a folder itself and the one above it, never for a file in it.
pub fn dot_name(name: &[u8]) -> bool {
    matches!(name, b"." | b"..")
}

/// Whether a row can have this name. An index file with any other is refused.
pub fn usable_name(name: &[u8]) -> bool {
    !name.is_empty() && !dot_name(name) && !name.contains(&0)
}

pub fn cmp_fold(a: &[u8], b: &[u8]) -> Ordering {
    for (&x, &y) in a.iter().zip(b) {
        let (x, y) = (x.to_ascii_lowercase(), y.to_ascii_lowercase());
        if x != y {
            return x.cmp(&y);
        }
    }
    a.len().cmp(&b.len())
}

/// The first eight folded bytes, so that most comparisons need no name lookup.
#[inline]
pub fn sort_key(name: &[u8]) -> u64 {
    let mut k = [0u8; 8];
    match name.first_chunk::<8>() {
        Some(b) => k = *b,
        None => k[..name.len()].copy_from_slice(name),
    }
    k.make_ascii_lowercase();
    u64::from_be_bytes(k)
}

/// A row and what it is sorted by.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Ranked {
    pub key: u64,
    pub row: u32,
}

/// Sorts by `key`, eleven bits at a time from the lowest, leaving out those that are the same in every key. Each round keeps
/// the order of the one before, so equal keys stay as they came.
pub(crate) fn by_digits(ks: Vec<Ranked>) -> Vec<Ranked> {
    let Some(&first) = ks.first() else { return ks };
    let differ = ks.iter().fold(0, |d, k| d | (k.key ^ first.key));
    let mut to = vec![Ranked::default(); ks.len()];
    let mut from = ks;
    let mut rounds: Vec<_> =
        (0..64).step_by(11).filter(|shift| (differ >> shift) & 2047 != 0).map(|shift| (shift, vec![0u32; 2048])).collect();
    // How many keys have each digit is the same in every round, so they are read once.
    for k in &from {
        for (shift, at) in &mut rounds {
            at[((k.key >> *shift) & 2047) as usize] += 1;
        }
    }
    for (shift, mut at) in rounds {
        let mut sum = 0;
        for n in &mut at {
            sum += std::mem::replace(n, sum);
        }
        for k in &from {
            let c = &mut at[((k.key >> shift) & 2047) as usize];
            to[*c as usize] = *k;
            *c += 1;
        }
        std::mem::swap(&mut from, &mut to);
    }
    from
}

impl Index {
    /// Calls `run` for each stretch of `sorted` with more than one row and equal keys.
    fn ties(sorted: &mut [Ranked], mut run: impl FnMut(&mut [Ranked])) {
        for tie in sorted.chunk_by_mut(|a, b| a.key == b.key) {
            if tie.len() > 1 {
                run(tie);
            }
        }
    }

    /// Breaks ties between rows whose names agree in their first `off` bytes.
    fn sort_ties(&self, tie: &mut [Ranked], off: usize) {
        if tie.len() < 256 || off >= 24 {
            tie.sort_unstable_by(|a, b| {
                let (x, y) = (self.name(a.row as usize), self.name(b.row as usize));
                let c = if x.len() >= off && y.len() >= off { cmp_fold(&x[off..], &y[off..]) } else { cmp_fold(x, y) };
                c.then(a.row.cmp(&b.row))
            });
            return;
        }
        let ks =
            tie.iter().map(|t| Ranked { key: sort_key(self.name(t.row as usize).get(off..).unwrap_or_default()), row: t.row }).collect();
        tie.copy_from_slice(&by_digits(ks));
        Self::ties(tie, |t| self.sort_ties(t, off + 8));
    }

    /// Sorts `rows`, which are in row order, by name; equal names keep that order.
    pub fn sort_names(&self, rows: &mut [u32]) {
        if rows.len() <= 1 {
            return;
        }
        let mut ks: Vec<Ranked> = rows.iter().map(|&r| Ranked { key: sort_key(self.name(r as usize)), row: r }).collect();
        if ks.len() < 1024 {
            ks.sort_unstable_by(|a, b| {
                a.key.cmp(&b.key).then_with(|| cmp_fold(self.name(a.row as usize), self.name(b.row as usize))).then(a.row.cmp(&b.row))
            });
        } else {
            ks = by_digits(ks);
            Self::ties(&mut ks, |t| self.sort_ties(t, 8));
        }
        for (r, k) in rows.iter_mut().zip(&ks) {
            *r = k.row;
        }
    }
}

/// Rows in any order, gathered before an index is built.
#[derive(Clone, Debug)]
pub struct Builder {
    pub names: Vec<u8>,
    pub off: Vec<u32>,
    pub parent: Vec<u32>,
    pub rec: Vec<u32>,
    pub seq: Vec<u16>,
    pub size: Vec<u64>,
    pub mtime: Vec<u32>,
    pub flags: Vec<u8>,
}

/// Whether one more row, with a name of `name` bytes, keeps within the 32-bit row numbers and name offsets.
pub(crate) fn fits(rows: usize, names: usize, name: usize) -> bool {
    rows < 0xFFFF_FFF0 && names + name + 1 < 0xFFFF_FFFF
}

impl Default for Builder {
    fn default() -> Self {
        Builder::new()
    }
}

impl Builder {
    pub fn new() -> Builder {
        Builder::with_room(0, 0)
    }

    fn with_room(rows: usize, names: usize) -> Builder {
        let mut off = Vec::with_capacity(rows + 1);
        off.push(0);
        Builder {
            names: Vec::with_capacity(names),
            off,
            parent: Vec::with_capacity(rows),
            rec: Vec::with_capacity(rows),
            seq: Vec::with_capacity(rows),
            size: Vec::with_capacity(rows),
            mtime: Vec::with_capacity(rows),
            flags: Vec::with_capacity(rows),
        }
    }

    pub fn len(&self) -> usize {
        self.rec.len()
    }
    pub fn is_empty(&self) -> bool {
        self.rec.is_empty()
    }
    pub(crate) fn name(&self, i: usize) -> &[u8] {
        &self.names[self.off[i] as usize..self.off[i + 1] as usize - 1]
    }

    /// Adds a row. Rows that would overflow the 32-bit row numbers or name offsets are refused, and so is a record without a number.
    #[allow(clippy::too_many_arguments)]
    #[must_use = "a row that does not fit is left out"]
    pub fn add(&mut self, rec: u32, seq: u16, parent: u32, flags: u8, size: u64, mtime: u32, name: &[u8]) -> bool {
        if rec == NONE || !fits(self.rec.len(), self.names.len(), name.len()) {
            return false;
        }
        self.names.extend_from_slice(name);
        self.names.push(0);
        self.off.push(self.names.len() as u32);
        self.parent.push(parent);
        self.rec.push(rec);
        self.seq.push(seq);
        self.size.push(size);
        self.mtime.push(mtime);
        self.flags.push(flags & !(F_DEAD | F_WIDE) | if has_wide(name) { F_WIDE } else { 0 });
        true
    }

    fn add_from(&mut self, b: &Builder, i: usize) -> bool {
        self.add(b.rec[i], b.seq[i], b.parent[i], b.flags[i], b.size[i], b.mtime[i], b.name(i))
    }

    /// Appends every row of `more`, except those whose record was struck out with `NONE`.
    pub fn join(&mut self, more: &Builder) {
        for i in 0..more.len() {
            if more.rec[i] != NONE {
                let _ = self.add_from(more, i);
            }
        }
    }

    /// Sorts the rows by record, resolves parents to rows and computes the name order.
    pub fn finish(self) -> Index {
        let n = self.rec.len();
        if n == 0 {
            return Index::new();
        }
        let b = if self.rec.is_sorted() {
            self
        } else {
            let mut keys: Vec<u64> = self.rec.iter().zip(0u64..).map(|(&r, i)| u64::from(r) << 32 | i).collect();
            keys.sort_unstable();
            let mut out = Builder::with_room(n, self.names.len());
            for k in keys {
                // They all fitted before.
                let _ = out.add_from(&self, (k & 0xFFFF_FFFF) as usize);
            }
            out
        };
        let mut ix = Index {
            names: b.names,
            off: b.off,
            parent: b.parent,
            rec: b.rec,
            seq: b.seq,
            size: b.size,
            mtime: b.mtime,
            flags: b.flags,
            base: n,
            ..Index::new()
        };
        ix.link_parents();
        ix.prune();
        let mut rows: Vec<u32> = (0..n as u32).collect();
        ix.sort_names(&mut rows);
        ix.order = rows;
        ix
    }
}

/// What `depths` says of a row that doesn't hang from the root.
pub const LOOSE: u16 = 0xFFFF;
const SEEN: u16 = 0xFFFE;

/// How far each row is below `root`, which is 1. Visits every row twice at most, and ends on cycles.
pub fn depths(parent: &[u32], root: u32) -> Vec<u16> {
    let mut out = vec![0u16; parent.len()];
    for i in 0..parent.len() {
        let mut at = i as u32;
        let mut steps = 0usize;
        let mut from = LOOSE;
        loop {
            let d = out[at as usize];
            if d != 0 {
                from = if d == SEEN { LOOSE } else { d };
                break;
            }
            if at == root {
                out[at as usize] = 1;
                from = 1;
                break;
            }
            out[at as usize] = SEEN;
            steps += 1;
            if parent[at as usize] == NONE {
                break;
            }
            at = parent[at as usize];
        }
        at = i as u32;
        while steps > 0 {
            out[at as usize] = if from == LOOSE || from as usize + steps > MAX_DEPTH { LOOSE } else { from + steps as u16 };
            at = parent[at as usize];
            steps -= 1;
        }
    }
    out
}

/// Follows a directory through the renames of a batch.
fn current(moved: &Moved, row: u32) -> u32 {
    let mut at = row;
    while let Some(&next) = moved.get(&at) {
        at = next;
    }
    at
}

impl Index {
    /// Drops rows that no chain of folders ties to the root, such as those in a folder nobody listed. They have no path, so
    /// nobody could open them.
    fn prune(&mut self) {
        let deep = depths(&self.parent, self.root());
        for (f, d) in self.flags.iter_mut().zip(deep) {
            if d == LOOSE && *f & F_DEAD == 0 {
                *f |= F_DEAD;
                self.dead += 1;
            }
        }
    }

    /// Turns parent record numbers into row numbers.
    fn link_parents(&mut self) {
        let n = self.base;
        let top = self.rec[n - 1] as usize;
        // A table is faster, but only when record numbers are dense enough to trust its size.
        let mut table = if top < n * 16 + 1_048_576 { vec![NONE; top + 1] } else { vec![] };
        if !table.is_empty() {
            // Directories only: a file can't be a parent.
            for i in 0..n {
                if self.is_dir(i) {
                    table[self.rec[i] as usize] = i as u32;
                }
            }
        }
        for i in 0..n {
            let want = self.parent[i];
            let at = if want == NONE || self.rec[i] == ROOT_REC {
                NONE
            } else if !table.is_empty() {
                table.get(want as usize).copied().unwrap_or(NONE)
            } else {
                let k = self.lower_bound(want);
                if k < n && self.rec[k] == want && self.is_dir(k) { k as u32 } else { NONE }
            };
            self.parent[i] = if at == i as u32 { NONE } else { at };
        }
    }

    fn kill(&mut self, hits: &mut Vec<u32>, i: u32) {
        if !self.is_dead(i as usize) {
            hits.push(i);
            self.flags[i as usize] |= F_DEAD;
            self.dead += 1;
        }
    }

    /// Applies a batch of changes. Each says what a record is like now, so only the last one for a record counts. A renamed
    /// directory gets a new row and its children are moved to it in one pass over the parent column, however many directories
    /// the batch renames. Returns the rows that were added, changed or dropped.
    ///
    /// Every live row hangs from the root afterwards: what is in a deleted folder goes with it, and so does a file whose
    /// folder is unknown. A folder that would end up below itself stays where it was.
    pub fn apply(&mut self, changes: &[Change]) -> Vec<u32> {
        let mut hits = Vec::new();
        if changes.is_empty() {
            return hits;
        }
        let first = self.len();
        let mut moved = Moved::default();
        let mut last: NumMap<u32, usize> = NumMap::default();
        for (i, c) in changes.iter().enumerate() {
            if let Some(rec) = c.rec() {
                last.insert(rec, i);
            }
        }
        // Deleted files go first. NTFS gives their numbers to new files at once, and a new file must not find the old owner of
        // its folder's number.
        // A file can come before the folder it was moved into, so it waits until that folder is known.
        let mut waiting: Vec<&[Row]> = Vec::new();
        for (i, c) in changes.iter().enumerate() {
            let Some(rec) = c.rec() else { continue };
            if last.get(&rec) != Some(&i) {
                continue;
            }
            for k in self.rows_of(rec) {
                let goes = match c {
                    Change::Gone(_) => true,
                    Change::Taken { seq, .. } => self.seq[k as usize] != *seq,
                    Change::Set(rows) => self.seq[k as usize] != rows[0].seq || (self.flags[k as usize] ^ rows[0].flags) & F_DIR != 0,
                };
                if goes {
                    self.kill(&mut hits, k);
                }
            }
            if let Change::Set(rows) = c {
                waiting.push(rows);
            }
        }
        let mut give_up = false;
        while !waiting.is_empty() {
            let before = waiting.len();
            waiting.retain(|rows| {
                let now = give_up || self.ready(&moved, rows);
                if now {
                    self.set(&mut moved, &mut hits, rows);
                }
                !now
            });
            give_up = waiting.len() == before;
        }
        if !moved.is_empty() {
            let mut hit = vec![false; self.len()];
            for &k in moved.keys() {
                hit[k as usize] = true;
            }
            for p in &mut self.parent {
                if *p != NONE && hit[*p as usize] {
                    *p = current(&moved, *p);
                }
            }
        }
        self.sweep(&moved, &mut hits);
        if self.len() > first {
            self.merge_order(first);
        }
        hits
    }

    /// Drops what is left in deleted folders.
    fn sweep(&mut self, moved: &Moved, hits: &mut Vec<u32>) {
        let mut hit = vec![];
        for &r in hits.iter() {
            if self.is_dead(r as usize) && self.is_dir(r as usize) && !moved.contains_key(&r) {
                if hit.is_empty() {
                    hit = vec![false; self.len()];
                }
                hit[r as usize] = true;
            }
        }
        let mut more = !hit.is_empty();
        while more {
            more = false;
            for i in 0..self.len() {
                let p = self.parent[i];
                if p == NONE || !hit[p as usize] || self.is_dead(i) {
                    continue;
                }
                self.kill(hits, i as u32);
                if self.is_dir(i) {
                    hit[i] = true;
                    more = true;
                }
            }
        }
    }

    /// Whether the folders the rows go in are known, and no folder would be below itself there. That can pass, because its new
    /// parent may be moving out of it later in the batch.
    fn ready(&self, moved: &Moved, rows: &[Row]) -> bool {
        rows.iter().all(|r| {
            r.rec == ROOT_REC || self.folder(r.parent).is_some_and(|up| r.flags & F_DIR == 0 || !self.below_itself(moved, r.rec, up))
        })
    }

    /// Whether folder `rec` would be below itself in `up`: `up` or a folder above it is then its own row. Goes on through dead
    /// folders, since what is in them may yet be moved out.
    fn below_itself(&self, moved: &Moved, rec: u32, up: u32) -> bool {
        let mut at = up as usize;
        for _ in 0..MAX_DEPTH {
            if self.rec[at] == rec && !self.is_dead(at) {
                return true;
            }
            if self.parent[at] == NONE {
                return false;
            }
            at = current(moved, self.parent[at]) as usize;
        }
        true
    }

    fn set(&mut self, moved: &mut Moved, hits: &mut Vec<u32>, rows: &[Row]) {
        if let [row] = rows {
            return self.put(moved, hits, row, false);
        }
        for i in self.rows_of(rows[0].rec) {
            let kept = rows.iter().any(|r| {
                let up = self.folder(r.parent).unwrap_or(NONE);
                current(moved, self.parent[i as usize]) == up && self.name(i as usize) == r.name
            });
            if !kept {
                self.kill(hits, i);
            }
        }
        for r in rows {
            self.put(moved, hits, r, true);
        }
    }

    /// Gives a record one name. Rows of an earlier owner of the record are dead already. `link` leaves the record's other names
    /// alone.
    fn put(&mut self, moved: &mut Moved, hits: &mut Vec<u32>, row: &Row, link: bool) {
        let up = if row.rec == ROOT_REC { NONE } else { self.folder(row.parent).unwrap_or(NONE) };
        let lost = up == NONE && row.rec != ROOT_REC;
        let flags = row.flags & !(F_DEAD | F_WIDE) | if has_wide(&row.name) { F_WIDE } else { 0 };
        // A loop of folders would cut them all off from the root. What takes the new parent out of this one isn't known,
        // perhaps not yet, so it stays where it was, under its old name.
        if up != NONE && flags & F_DIR != 0 && self.below_itself(moved, row.rec, up) {
            for i in self.rows_of(row.rec) {
                let k = i as usize;
                self.size[k] = row.size;
                self.mtime[k] = row.mtime;
                self.flags[k] = flags & !F_WIDE | self.flags[k] & F_WIDE;
                hits.push(i);
            }
            return;
        }
        // When there is no room for a new row, the old one is better than none.
        let space = fits(self.len(), self.names.len(), row.name.len());
        let mut replaced = NONE;
        let mut found = false;
        for i in self.rows_of(row.rec) {
            let k = i as usize;
            if !lost && current(moved, self.parent[k]) == up && self.name(k) == row.name {
                self.size[k] = row.size;
                self.mtime[k] = row.mtime;
                self.flags[k] = flags;
                found = true;
                hits.push(i);
            } else if !link && (lost || space) {
                self.kill(hits, i);
                if flags & F_DIR != 0 {
                    replaced = i;
                }
            }
        }
        if found || lost || !space {
            return;
        }
        let at = self.len() as u32;
        hits.push(at);
        self.names.extend_from_slice(&row.name);
        self.names.push(0);
        self.off.push(self.names.len() as u32);
        self.parent.push(up);
        self.rec.push(row.rec);
        self.seq.push(row.seq);
        self.size.push(row.size);
        self.mtime.push(row.mtime);
        self.flags.push(flags);
        if let Some(prev) = self.late.insert(row.rec, at) {
            self.late_prev.insert(at, prev);
        }
        if replaced != NONE {
            moved.insert(replaced, at);
        }
    }

    /// Merges the rows from `first` on into the name order. Dead rows stay until the next `compact`, so a small change costs
    /// one shift of the column and no pass over the names.
    fn merge_order(&mut self, first: usize) {
        let mut fresh: Vec<u32> = (first..self.len()).filter(|&i| !self.is_dead(i)).map(|i| i as u32).collect();
        self.sort_names(&mut fresh);
        let mut end = self.order.len();
        self.order.resize(end + fresh.len(), 0);
        for (k, &r) in fresh.iter().enumerate().rev() {
            let name = self.name(r as usize);
            let lo = self.order[..end].partition_point(|&o| cmp_fold(self.name(o as usize), name) != Ordering::Greater);
            self.order.copy_within(lo..end, lo + k + 1);
            self.order[lo + k] = r;
            end = lo;
        }
    }

    /// Rebuilds without dead rows, so that late rows join the sorted base.
    pub fn compact(&self) -> Index {
        let mut b = Builder::new();
        for i in 0..self.len() {
            if self.is_dead(i) {
                continue;
            }
            let p = self.parent[i];
            // The record of a dead folder may belong to another one by now.
            let up = if p == NONE || self.is_dead(p as usize) { NONE } else { self.rec[p as usize] };
            let _ = b.add(self.rec[i], self.seq[i], up, self.flags[i], self.size[i], self.mtime[i], self.name(i));
        }
        Index { serial: self.serial, journal: self.journal, next_usn: self.next_usn, ..b.finish() }
    }
}
