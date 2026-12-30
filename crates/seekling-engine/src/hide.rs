//! Folders to leave out of the results. Their files stay in the index, so that taking a folder back needs no scan.

use crate::index::*;
use crate::search::{last_slash, trim_slashes};
use crate::text::{fold_into, fold_text};

/// What to leave out, folded: full paths such as `c:\windows\winsxs`, and bare names such as `node_modules`, which stand for
/// every folder of that name.
#[derive(Clone, Debug, Default)]
pub struct Hide {
    list: Vec<Vec<u8>>,
}

impl Hide {
    pub fn new<S: AsRef<str>>(folders: &[S]) -> Hide {
        let folded = folders.iter().map(|f| fold_text(trim_slashes(f.as_ref().as_bytes())));
        Hide { list: folded.filter(|b| !b.is_empty()).collect() }
    }

    pub fn is_empty(&self) -> bool {
        self.list.is_empty()
    }

    /// Whether row `i` is one of the folders themselves.
    fn names(&self, ix: &Index, i: usize, buf: &mut Vec<u8>) -> bool {
        if ix.flags[i] & (F_DIR | F_DEAD) != F_DIR {
            return false;
        }
        fold_into(ix.name(i), buf);
        let mut path = None;
        self.list.iter().any(|want| {
            let cut = last_slash(want);
            if cut == want.len() {
                return buf == want;
            }
            // Few have the right name, so whole paths are put together only for them.
            buf[..] == want[cut + 1..]
                && path.get_or_insert_with(|| {
                    let mut whole = Vec::new();
                    ix.path_into(i, &mut whole);
                    fold_text(&whole)
                }) == want
        })
    }
}

const SHOWN: u8 = 1;
const LEFT_OUT: u8 = 2;

impl Index {
    /// A bit for every row that is one of the folders or below one. Nothing to leave out gives no bits at all.
    pub fn hidden(&self, h: &Hide) -> Vec<u64> {
        if h.is_empty() {
            return vec![];
        }
        let mut buf = Vec::new();
        let mut state: Vec<u8> = (0..self.len()).map(|i| if h.names(self, i, &mut buf) { LEFT_OUT } else { 0 }).collect();
        let mut chain = [0u32; MAX_DEPTH];
        let mut out = vec![0u64; self.len().div_ceil(64)];
        for i in 0..self.len() {
            let mut at = i as u32;
            let mut n = 0;
            while at != NONE && state[at as usize] == 0 && n < MAX_DEPTH {
                chain[n] = at;
                n += 1;
                at = self.parent[at as usize];
            }
            let got = if at == NONE { SHOWN } else { state[at as usize].max(SHOWN) };
            for &j in &chain[..n] {
                state[j as usize] = got;
            }
            if state[i] == LEFT_OUT {
                out[i >> 6] |= 1 << (i & 63);
            }
        }
        out
    }

    /// Brings the bits up to date after `apply` returned `hits`.
    pub fn hidden_again(&self, h: &Hide, bits: &mut Vec<u64>, hits: &[u32]) {
        if h.is_empty() || hits.is_empty() {
            return;
        }
        // A folder that got another name or place took everything below it along.
        if hits.iter().map(|&r| r as usize).any(|i| self.is_dead(i) && self.is_dir(i) && self.folder(self.rec[i]).is_some()) {
            *bits = self.hidden(h);
            return;
        }
        if bits.len() < self.len().div_ceil(64) {
            bits.resize(self.len().div_ceil(64), 0);
        }
        // A new folder has a lower number than what is new in it.
        let mut rows = hits.to_vec();
        rows.sort_unstable();
        let mut buf = Vec::new();
        for i in rows.into_iter().map(|r| r as usize) {
            let up = self.parent[i];
            if (up != NONE && is_hidden(bits, up as usize)) || h.names(self, i, &mut buf) {
                bits[i >> 6] |= 1 << (i & 63);
            } else {
                bits[i >> 6] &= !(1 << (i & 63));
            }
        }
    }
}

pub fn is_hidden(bits: &[u64], i: usize) -> bool {
    bits.get(i >> 6).is_some_and(|w| w >> (i & 63) & 1 == 1)
}

/// Takes the rows that are left out from what a search found.
pub fn leave_hidden(found: &mut [u64], bits: &[u64]) {
    for (f, b) in found.iter_mut().zip(bits) {
        *f &= !b;
    }
}
