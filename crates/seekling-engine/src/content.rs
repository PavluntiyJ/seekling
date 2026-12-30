//! Looks for text in the bytes of a file, without regard to case, as UTF-8, as UTF-16 and in code pages. And finds files that
//! have something in common.

use crate::digest::{digest, mix64};
use crate::index::*;
use crate::query::{SAME_ATTRIB, SAME_MODIFIED, SAME_NAME, SAME_NAME_PART, SAME_SIZE};
use crate::search::sorted;
use crate::simd;
use crate::text::{fold_text, lossy, lower_char, upper_char};

/// A character's bytes in lower and in upper case.
pub type BothCases = (Vec<u8>, Vec<u8>);

/// One way to write the text.
#[derive(Clone, Debug)]
struct Way {
    chars: Vec<BothCases>,
    first: [u8; 2],
    last: [u8; 2],
    /// Total length in bytes, if every character is as long in lower as in upper case.
    fixed: Option<usize>,
}

#[derive(Clone, Debug, Default)]
pub struct Needle {
    ways: Vec<Way>,
    pub longest: usize,
}

/// Each character of a text in lower and in upper case.
pub fn both_cases(text: &[u8]) -> Vec<(char, char)> {
    lossy(text).chars().map(|c| (lower_char(c), upper_char(c))).collect()
}

/// Which encoding to look for in raw text files (`content:` tries UTF-8, UTF-16LE and code pages).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Encoding {
    Auto,
    Utf8,
    Utf16Le,
    Utf16Be,
    Ansi,
}

impl Needle {
    pub fn new(text: &[u8]) -> Needle {
        Needle::for_encoding(text, Encoding::Auto)
    }

    /// For `Ansi` this looks for nothing until `also` is told how the code page writes the text.
    pub fn for_encoding(text: &[u8], enc: Encoding) -> Needle {
        let utf8 = |c: char| c.encode_utf8(&mut [0; 4]).as_bytes().to_vec();
        let le = |c: char| c.encode_utf16(&mut [0; 2]).iter().flat_map(|u| u.to_le_bytes()).collect();
        let be = |c: char| c.encode_utf16(&mut [0; 2]).iter().flat_map(|u| u.to_be_bytes()).collect();
        let chars = both_cases(text);
        let mut n = Needle::default();
        let mut add = |write: &dyn Fn(char) -> Vec<u8>| n.also(chars.iter().map(|&(a, b)| (write(a), write(b))).collect());
        match enc {
            Encoding::Auto => {
                add(&utf8);
                add(&le);
            }
            Encoding::Utf8 => add(&utf8),
            Encoding::Utf16Le => add(&le),
            Encoding::Utf16Be => add(&be),
            Encoding::Ansi => {}
        }
        n
    }

    /// Looks for the text written in this way too. No character may be empty.
    pub fn also(&mut self, chars: Vec<BothCases>) {
        if chars.iter().any(|c| c.0.is_empty() || c.1.is_empty()) {
            return;
        }
        let (Some(a), Some(z)) = (chars.first(), chars.last()) else { return };
        let (first, last) = ([a.0[0], a.1[0]], [z.0[z.0.len() - 1], z.1[z.1.len() - 1]]);
        let len = chars.iter().map(|c| c.0.len().max(c.1.len())).sum();
        self.longest = self.longest.max(len);
        let fixed = chars.iter().all(|c| c.0.len() == c.1.len()).then_some(len);
        self.ways.push(Way { chars, first, last, fixed });
    }

    pub fn found(&self, hay: &[u8]) -> bool {
        self.ways.iter().any(|w| match w.fixed {
            Some(len) if hay.len() < len => false,
            Some(len) => simd::each_pair(hay, 0, hay.len() - len + 1, len - 1, w.first, w.last, |p| w.matches(&hay[p..])),
            None => simd::each_pair(hay, 0, hay.len(), 0, w.first, w.first, |p| w.matches(&hay[p..])),
        })
    }
}

impl Way {
    /// Whether the text is at the start of `hay`.
    fn matches(&self, mut hay: &[u8]) -> bool {
        self.chars.iter().all(|c| {
            let rest = hay.strip_prefix(&c.0[..]).or_else(|| hay.strip_prefix(&c.1[..]));
            rest.map(|r| hay = r).is_some()
        })
    }
}

/// The name without its extension. A name that starts with its only dot has none.
fn stem(name: &[u8]) -> &[u8] {
    match name.iter().rposition(|&c| c == b'.') {
        Some(dot) if dot > 0 => &name[..dot],
        _ => name,
    }
}

impl Index {
    /// What two files must share to count as duplicates: name, size, modified date, name without extension, or attributes.
    pub fn twin_key(&self, i: usize, how: u32) -> u64 {
        if how == SAME_SIZE {
            return self.size[i];
        }
        let mut h = 0;
        if how & SAME_SIZE != 0 {
            h = mix64(h ^ self.size[i]);
        }
        if how & SAME_MODIFIED != 0 {
            h = mix64(h ^ u64::from(self.mtime[i]));
        }
        if how & SAME_ATTRIB != 0 {
            h = mix64(h ^ u64::from(self.flags[i] & (F_DIR | F_HIDDEN | F_SYSTEM | F_REPARSE)));
        }
        if how & SAME_NAME != 0 {
            digest(&fold_text(self.name(i)), h)
        } else if how & SAME_NAME_PART != 0 {
            digest(&fold_text(stem(self.name(i))), h)
        } else {
            h
        }
    }

    /// Keeps only the rows in `rows` that share `how` (name, size, date, stem, or attributes) with another row in `rows`.
    pub fn dupes(&self, rows: &[u32], how: u32) -> Vec<u32> {
        let keys: Vec<u64> = rows.iter().map(|&r| self.twin_key(r as usize, how)).collect();
        rows.iter().zip(twins(&keys)).filter(|(_, twin)| *twin).map(|(&r, _)| r).collect()
    }
}

/// Which of the keys occur more than once.
pub fn twins(keys: &[u64]) -> Vec<bool> {
    let order = sorted(keys.iter().zip(0..).map(|(&key, row)| Ranked { key, row }).collect());
    let mut out = vec![false; keys.len()];
    for w in order.windows(2) {
        let (a, b) = (w[0] as usize, w[1] as usize);
        if keys[a] == keys[b] {
            out[a] = true;
            out[b] = true;
        }
    }
    out
}
