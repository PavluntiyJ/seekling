//! One search from start to end, for `sf search`.

use crate::probe::{Probe, candidates};
use crate::scan::path_of;
use seekling_engine::{Index, Query, count_bits, find_bits, pick};
use std::sync::atomic::AtomicU64;

/// How many paths are made at once for questions to the disk. The server locks the index meanwhile.
pub(crate) const AT_ONCE: usize = 2048;

/// The matching rows in name order, and whether there were too many files to read them all.
pub fn find(ix: &Index, q: &Query) -> (Vec<u32>, bool) {
    let stamp = AtomicU64::new(1);
    let bits = find_bits(ix, q, &stamp, 1);
    let mut rows = pick(&bits, ix, count_bits(&bits), &stamp, 1);
    let mut more = false;
    if !q.late.is_empty() {
        let few;
        (few, more) = candidates(ix, rows, q);
        let probe = Probe::new(q);
        rows = Vec::new();
        for part in few.chunks(AT_ONCE) {
            let part: Vec<_> = part.iter().map(|&r| (r, path_of(ix, r as usize))).collect();
            rows.append(&mut probe.passing(&part, &stamp, 1));
        }
    }
    if q.dupe != 0 {
        rows = ix.dupes(&rows, q.dupe);
    }
    if q.limit > 0 {
        rows.truncate(q.limit as usize);
    }
    (rows, more)
}
