//! Rows of the list, without any Windows calls.

use seekling_engine::{highlight_spans, utc_fields};
use seekling_native::local_time;
use std::collections::{HashMap, HashSet};

/// The column to sort by and whether downwards, after a click on a heading. Nothing for a column that isn't there: the number comes
/// in a message.
pub fn clicked(col: i32, sort: usize, desc: bool) -> Option<(usize, bool)> {
    let c = usize::try_from(col).ok().filter(|&c| c < 8)?;
    // The largest, the newest and the most used are what people look for first.
    Some((c, if c == sort { !desc } else { c == 2 || c >= 4 }))
}

/// How many kinds of file are remembered. An extension is whatever a name ends in, so there is no end of them.
pub const MAX_KINDS: usize = 4096;

/// Remembers the icon and type name of a kind of file. When full, all are forgotten and asked for again.
pub fn keep_kind(kinds: &mut HashMap<String, (i32, String)>, key: String, kind: (i32, String)) {
    if kinds.len() >= MAX_KINDS {
        kinds.clear();
    }
    kinds.insert(key, kind);
}

/// Where a new result holds the rows that were selected and the one that had the focus: their positions. `picked` and `focus` are
/// numbers as in `rows`.
///
/// A result has millions of rows and a wanted one may no longer be in it, which takes a look at every row. So each is tried against
/// a small table of bits before the set.
pub fn find_rows(rows: &[u32], picked: &[u32], focus: Option<u32>) -> (Vec<usize>, Option<usize>) {
    let (mut keep, mut at) = (Vec::new(), None);
    let place = |id: u32| (id as usize >> 6 & 1023, 1u64 << (id & 63));
    let mut may = [0u64; 1024];
    let ids: HashSet<u32> = picked.iter().copied().collect();
    for &id in ids.iter().chain(&focus) {
        let (word, bit) = place(id);
        may[word] |= bit;
    }
    // A row that is focused and selected counts twice, and is taken off twice.
    let mut left = ids.len() + usize::from(focus.is_some());
    for (i, &id) in rows.iter().enumerate() {
        if left == 0 {
            break;
        }
        let (word, bit) = place(id);
        if may[word] & bit == 0 {
            continue;
        }
        if focus == Some(id) {
            at = Some(i);
            left -= 1;
        }
        if ids.contains(&id) {
            keep.push(i);
            left -= 1;
        }
    }
    (keep, at)
}

/// Formats a unix UTC timestamp as local `YYYY-MM-DD hh:mm`.
pub fn time_text(unix: u32) -> String {
    if unix == 0 { None } else { local_time(utc_fields(unix)) }.map(crate::text::date_text).unwrap_or_default()
}

/// A name in pieces: what was searched for, and what is between. True for the bold ones. None at all if nothing is bold.
pub fn pieces(name: &str, terms: &[(Vec<u8>, bool)]) -> Vec<(String, bool)> {
    let b = name.as_bytes();
    let (mut out, mut at) = (Vec::new(), 0);
    let mut put = |from: usize, to: usize, bold: bool| {
        if to > from {
            out.push((String::from_utf8_lossy(&b[from..to]).into_owned(), bold));
        }
    };
    let spans = highlight_spans(b, terms);
    for &(from, to) in &spans {
        put(at, from, false);
        put(from, to, true);
        at = to;
    }
    if !spans.is_empty() {
        put(at, b.len(), false);
    }
    out
}
