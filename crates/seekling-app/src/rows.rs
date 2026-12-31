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

/// The most rows that are selected one by one again after a refresh.
pub const MOST_KEPT: usize = 10_000;

/// The rows that are not selected, if all others of `total` are, and `count` is how many that is. `later` are those that came after everything
/// was selected. The user may have selected some of them since, or all, and those no longer count.
pub fn left_out(later: &[usize], count: usize, total: usize, selected: impl Fn(usize) -> bool) -> Option<Vec<usize>> {
    let left: Vec<usize> = later.iter().copied().filter(|&i| !selected(i)).collect();
    (count > 0 && count + left.len() == total).then_some(left)
}

/// The places in `rows` of those that were not in the list before, for when all of that was selected: nobody has chosen the new ones.
/// Nothing if there are more than `most`.
pub fn new_rows(rows: &[u32], before: impl Iterator<Item = u32>, most: usize) -> Option<Vec<usize>> {
    let mut had = vec![0u64; rows.iter().max().map_or(0, |&id| id as usize / 64 + 1)];
    for id in before {
        if let Some(word) = had.get_mut(id as usize / 64) {
            *word |= 1 << (id & 63);
        }
    }
    let is_new = |id: u32| had[id as usize / 64] >> (id & 63) & 1 == 0;
    let new: Vec<usize> = rows.iter().enumerate().filter(|&(_, &id)| is_new(id)).map(|(i, _)| i).take(most.saturating_add(1)).collect();
    (new.len() <= most).then_some(new)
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
