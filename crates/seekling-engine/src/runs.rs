//! How often files were opened from the results: the rows that a path stands for, and sorting by that.

use crate::digest::NumMap;
use crate::index::*;
use crate::query::{Leaf, Query};
use crate::search::{has_bit, last_slash, sorted};
use std::cmp::Ordering;

/// Whether the path of row `i` is `path`. It goes from the end up, so most rows are out after one name.
fn is_at(ix: &Index, i: usize, mut path: &[u8]) -> bool {
    let mut at = i;
    for _ in 0..MAX_DEPTH {
        let name = ix.name(at);
        // The name of a root can be a path itself, such as that of a folder on a server.
        if ix.parent[at] == NONE {
            return cmp_fold(path, name) == Ordering::Equal;
        }
        let Some(cut) = path.len().checked_sub(name.len()) else { return false };
        if cmp_fold(&path[cut..], name) != Ordering::Equal {
            return false;
        }
        path = &path[..cut];
        at = ix.parent[at] as usize;
        if !ix.name(at).ends_with(b"\\") {
            let Some(rest) = path.strip_suffix(b"\\") else { return false };
            path = rest;
        }
    }
    false
}

impl Index {
    /// The live rows with this path. ASCII letters match in either case; others have to be as the index has them.
    pub fn rows_at(&self, path: &[u8]) -> Vec<u32> {
        if path.is_empty() {
            return vec![];
        }
        let root = self.root();
        if root != NONE && is_at(self, root as usize, path) {
            return vec![root];
        }
        let cut = last_slash(path);
        if cut + 1 >= path.len() {
            return vec![];
        }
        let name = &path[cut + 1..];
        let rows = self.order[self.first_named(name)..].iter().copied();
        rows.take_while(|&r| cmp_fold(self.name(r as usize), name) == Ordering::Equal)
            .filter(|&r| !self.is_dead(r as usize) && is_at(self, r as usize, path))
            .collect()
    }
}

/// Whether the query asks how often something was opened, so that `Query.counted` has to be filled in.
pub fn asks_runs(q: &Query) -> bool {
    q.leaves.iter().any(|l| matches!(l, Leaf::Runs { .. }))
}

/// A byte for every row, 1 if it was opened between `lo` and `hi` times.
pub(crate) fn run_flags(ix: &Index, counted: &[(u32, u32)], lo: u64, hi: u64) -> Vec<u8> {
    let mut out = vec![u8::from(lo == 0); ix.len()];
    for &(row, n) in counted {
        if let Some(mark) = out.get_mut(row as usize) {
            *mark = u8::from((lo..=hi).contains(&n.into()));
        }
    }
    out
}

/// `rows`, which are in name order, sorted by how often they were opened. `counted` has the few that were at all. The others
/// stay in name order either way: after them if `desc`, before them if not.
pub fn by_runs(rows: Vec<u32>, counted: &[(u32, u32)], desc: bool) -> Vec<u32> {
    if counted.is_empty() {
        return rows;
    }
    // Nearly every row is told from the counted ones by a small table of bits.
    let place = |r: u32| r as usize & 0xFFFF;
    let mut may = vec![0u64; 1024];
    for c in counted {
        may[place(c.0) >> 6] |= 1 << (c.0 & 63);
    }
    let times: NumMap<u32, u32> = counted.iter().copied().collect();
    let mut few = Vec::new();
    let mut rest = Vec::with_capacity(rows.len());
    for row in rows {
        match if has_bit(&may, place(row)) { times.get(&row) } else { None } {
            Some(&n) => few.push(Ranked { key: u64::from(if desc { u32::MAX - n } else { n }), row }),
            None => rest.push(row),
        }
    }
    let mut top = sorted(few);
    if desc {
        top.append(&mut rest);
        return top;
    }
    rest.append(&mut top);
    rest
}
