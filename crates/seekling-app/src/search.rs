//! The thread that answers searches.

use crate::names::elsewhere;
use crate::shared::*;
use crate::text::{FILTERS, grouped};
use rayon::prelude::*;
use seekling_engine::{self as engine, BadQuery, Query, Ranked, SortBy, Sortable};
use seekling_native as native;
use std::sync::atomic::Ordering::Relaxed;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// How many files are asked about between two looks at whether the search is still wanted.
const BATCH: usize = 2048;

/// Runs searches until told to quit. A newer search makes the current one give up.
pub fn searcher(s: &Shared) {
    let mut last = Ask::default();
    // Refreshing a large result while files keep changing would keep a core busy, so refreshes rest for thirty times as long as
    // they take. What the user types never waits.
    let mut ready = Instant::now();
    let mut owed = false;
    loop {
        let left = if owed { ready.saturating_duration_since(Instant::now()).as_millis() as u32 + 1 } else { u32::MAX };
        s.wires.find.wait(left);
        let (ask, quit) = {
            let mut m = s.mail();
            (m.ask.take(), m.quit)
        };
        if quit {
            return;
        }
        let again = ask.is_none();
        if again && Instant::now() < ready {
            owed = true;
            continue;
        }
        owed = false;
        last = ask.unwrap_or(last);
        let reads = asks_disk(&engine::expand(&last.text, &last.own));
        let tell = |on: bool| {
            if reads {
                s.mail().reading = on;
                s.post(M_STATUS);
            }
        };
        tell(true);
        let found = search(s, &last, again);
        tell(false);
        if let Some(f) = found {
            ready = Instant::now() + f.took * 30;
            s.mail().found = Some(f);
            s.post(M_FOUND);
        }
    }
}

fn asks_disk(text: &str) -> bool {
    let t = text.to_ascii_lowercase();
    ["content:", "dc:", "da:"].iter().any(|w| t.contains(w))
}

/// Whether the search that `out` answers is still wanted.
fn still(s: &Shared, mine: u64) -> Option<()> {
    (s.stamp.load(Relaxed) == mine).then_some(())
}

/// Waits a moment, because somebody who is still typing needs no answer yet, and the disk no work. Nothing if they went on.
fn typed(s: &Shared, mine: u64) -> Option<()> {
    for _ in 0..15 {
        still(s, mine)?;
        std::thread::sleep(Duration::from_millis(20));
    }
    Some(())
}

/// Drops the rows that are no duplicates, and those that the disk says no to. Files are read without holding the lock. Nothing if
/// the search was replaced meanwhile, or the rows lost their meaning.
fn refine(s: &Shared, q: &Query, most: usize, out: &mut Found) -> Option<()> {
    // Duplicates among what is left: once before the disk is asked, to ask less, and once after.
    twins_only(s, q.dupe, out)?;
    if q.late.is_empty() {
        return Some(());
    }
    let probe = native::Probe::new(q);
    if probe.reads && out.rows.len() > most {
        let (all, most) = (grouped(out.rows.len()), grouped(most));
        out.error = format!("content: would read {all} files. Narrow it down to {most}, for example with ext: or path:");
        out.rows = vec![];
        return Some(());
    }
    if !out.again {
        typed(s, out.mine)?;
    }
    let mut kept = Vec::new();
    for rows in out.rows.chunks(BATCH) {
        still(s, out.mine)?;
        let paths = paths_of(s, out, rows)?;
        let yes: Vec<bool> = paths.par_iter().with_max_len(4).map(|p| probe.passes(p, &s.stamp, out.mine)).collect();
        kept.extend(rows.iter().zip(yes).filter(|x| x.1).map(|x| x.0));
    }
    still(s, out.mine)?;
    out.rows = kept;
    twins_only(s, q.dupe, out)
}

fn twins_only(s: &Shared, how: u32, out: &mut Found) -> Option<()> {
    if how == 0 {
        return Some(());
    }
    let keys = {
        let d = s.db();
        let mut keys = Vec::with_capacity(out.rows.len());
        for i in 0..out.rows.len() {
            if i & 16383 == 0 {
                still(s, out.mine)?;
            }
            let (v, r) = d.row(out, i)?;
            keys.push(v.ix.twin_key(r, how));
        }
        keys
    };
    let mut two = engine::twins(&keys).into_iter();
    out.rows.retain(|_| two.next().unwrap_or(false));
    Some(())
}

/// The paths of some of the results, empty for one that no server may be asked about. Nothing if the rows lost their meaning.
fn paths_of(s: &Shared, out: &Found, rows: &[u32]) -> Option<Vec<Vec<u8>>> {
    let far = native::far_letters();
    let d = s.db();
    if d.age != out.age {
        return None;
    }
    let path = |&id: &u32| {
        let (v, r) = locate(&out.bases, id);
        let v = &d.vols[v];
        let mut p = Vec::new();
        v.ix.path_into(r, &mut p);
        if elsewhere(&String::from_utf8_lossy(&p), &v.source, far) {
            p.clear();
        }
        p
    };
    Some(rows.iter().map(path).collect())
}

/// Asks the disk for the dates of the results and sorts by them. Files with one date stay in name order, and those without a date
/// count as the oldest.
fn sort_by_disk(s: &Shared, a: &Ask, by: ByDisk, out: &mut Found, at_once: bool) -> Option<()> {
    if out.rows.len() > a.most {
        let (all, most) = (grouped(out.rows.len()), grouped(a.most));
        out.error = format!("Sorting by this date would ask the disk about {all} files. Narrow it down to {most}");
        out.rows = vec![];
        return Some(());
    }
    if !at_once {
        typed(s, out.mine)?;
    }
    let mut ranked = Vec::with_capacity(out.rows.len());
    for rows in out.rows.chunks(BATCH) {
        still(s, out.mine)?;
        let paths = paths_of(s, out, rows)?;
        let date = |p: &Vec<u8>| {
            let ask = !p.is_empty() && still(s, out.mine).is_some();
            let (made, read) = if ask { native::file_times(&String::from_utf8_lossy(p)) } else { None }.unwrap_or_default();
            if by == ByDisk::Created { made } else { read }
        };
        let dates: Vec<u32> = paths.par_iter().with_max_len(4).map(date).collect();
        ranked.extend(rows.iter().zip(dates).map(|(&row, d)| Ranked { key: d.into(), row }));
    }
    still(s, out.mine)?;
    out.rows = engine::sorted(ranked);
    if a.desc {
        out.rows.reverse();
    }
    Some(())
}

/// Runs one search over every volume; `None` when a newer one has started.
pub fn search(s: &Shared, a: &Ask, again: bool) -> Option<Found> {
    let t = Instant::now();
    let mut out = Found { mine: a.mine, again, ..Found::default() };
    if let Some((name, query)) = engine::definition(&a.text) {
        out.error = if query.is_empty() {
            format!("Ctrl+H removes the filter {name}:")
        } else {
            format!("Ctrl+H saves this as the filter {name}:")
        };
        return Some(out);
    }
    let unix = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |t| t.as_secs() as i64);
    let mut q = match native::parse(FILTERS[a.filter].1, &engine::expand(&a.text, &a.own), unix) {
        Ok(q) => q,
        Err(e) => {
            let e: BadQuery = e;
            out.error = e.to_string();
            return Some(out);
        }
    };
    out.terms = engine::highlight_terms(&q);
    let by_name = matches!(a.sort, SortBy::Name);
    let (mut lists, mut keyed): (Vec<Vec<u32>>, Vec<Sortable>) = (vec![], vec![]);
    // The results that were opened before, and how often.
    let mut opened: Vec<(u32, u32)> = Vec::new();
    let counts = a.by_runs || engine::asks_runs(&q);
    {
        let mut d = s.db();
        out.age = d.age;
        out.bases = d.bases();
        for (v, &base) in d.vols.iter().zip(&out.bases) {
            if counts {
                q.counted = d.runs.rows(&v.ix);
                if a.by_runs {
                    opened.extend(q.counted.iter().map(|c| (base as u32 + c.0, c.1)));
                }
            }
            let mut bits = engine::find_bits_in(&v.ix, &q, v.source.as_bytes(), &s.stamp, a.mine);
            still(s, a.mine)?;
            engine::leave_hidden(&mut bits, &v.cut);
            let rows = engine::pick(&bits, &v.ix, engine::count_bits(&bits), &s.stamp, a.mine);
            still(s, a.mine)?;
            if by_name { lists.push(rows) } else { keyed.push(engine::keys(&v.ix, &rows, a.sort, &s.stamp, a.mine)) }
        }
        if lists.len() > 1 {
            out.rows = merge_names(s, &d, &lists, &out.bases, a.mine)?;
            lists.clear();
        }
        still(s, a.mine)?;
        // Asking the disk again after every change would never end, so such results wait for the next search.
        d.watch = (q.late.is_empty() && a.by.is_none()).then(|| q.clone());
    }
    for k in &mut keyed {
        still(s, a.mine)?;
        k.settle();
    }
    still(s, a.mine)?;
    if by_name {
        // With several drives they are merged already.
        out.rows = lists.pop().unwrap_or(out.rows);
    } else if matches!(a.sort, SortBy::Path) || keyed.len() == 1 {
        for (k, &base) in keyed.into_iter().zip(&out.bases) {
            out.rows.extend(engine::sorted(k.ks).into_iter().map(|r| base as u32 + r));
        }
    } else {
        let all = keyed.iter().zip(&out.bases);
        out.rows =
            engine::sorted(all.flat_map(|(k, &base)| k.ks.iter().map(move |k| Ranked { key: k.key, row: base as u32 + k.row })).collect());
    }
    still(s, a.mine)?;
    if a.desc && a.by.is_none() && !a.by_runs {
        out.rows.reverse();
    }
    refine(s, &q, a.most, &mut out)?;
    if let Some(by) = a.by
        && out.error.is_empty()
    {
        sort_by_disk(s, a, by, &mut out, again || !q.late.is_empty())?;
    }
    if a.by_runs {
        out.rows = engine::by_runs(std::mem::take(&mut out.rows), &opened, a.desc);
    }
    if q.limit > 0 {
        out.rows.truncate(q.limit as usize);
    }
    out.took = t.elapsed();
    Some(out)
}

/// Merges name-sorted lists of several volumes. The first eight letters settle most comparisons.
fn merge_names(s: &Shared, d: &Db, lists: &[Vec<u32>], bases: &[usize], mine: u64) -> Option<Vec<u32>> {
    let n = lists.iter().map(Vec::len).sum();
    let mut out = Vec::with_capacity(n);
    // For each volume that has rows left: the first letters of the next one's name, the name, where it is, and the volume.
    let next = |v: usize, at: usize| {
        let name = d.vols[v].ix.name(*lists[v].get(at)? as usize);
        Some((engine::sort_key(name), name, at, v))
    };
    let mut heads: Vec<_> = (0..lists.len()).filter_map(|v| next(v, 0)).collect();
    while let Some((i, &(_, _, at, v))) =
        heads.iter().enumerate().min_by(|(_, a), (_, b)| a.0.cmp(&b.0).then_with(|| engine::cmp_fold(a.1, b.1)))
    {
        if out.len() & 16383 == 0 {
            still(s, mine)?;
        }
        out.push(bases[v] as u32 + lists[v][at]);
        match next(v, at + 1) {
            Some(head) => heads[i] = head,
            // The order of the others decides between equal names.
            None => _ = heads.remove(i),
        }
    }
    Some(out)
}
