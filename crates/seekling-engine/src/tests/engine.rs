use super::*;
use crate::text::{fold_owned, fold_text, lower};
use std::cmp::Ordering;

#[test]
fn paths_follow_parents_whatever_order_rows_came_in() {
    let ix = sample();
    assert_eq!(one(&ix, 41), r"C:\Projects\src\main.blood");
    assert_eq!(one(&ix, 5), "C:");
}

#[test]
fn query_syntax_finds_what_the_guide_says() {
    let ix = sample();
    for (text, want) in [
        ("report.pdf", "Report.PDF,report.pdf"),
        ("exact:REPORT.pdf", "Report.PDF,report.pdf"),
        ("ext:zip;blood", "backup.zip,main.blood"),
        ("folder:projects", "Projects"),
        ("folder:", "C:,Projects,src"),
        ("size:>1gb", "backup.zip"),
        ("size:1mb..5mb", "Report.PDF"),
        (r"path:projects\src file:", "a report (1).tmp,main.blood,Straße Übung.txt"),
        ("path:projects/src .blood", "main.blood"),
        ("regex:.*back.*", "backup.zip"),
        (r"regex:^(main|backup)\.", "backup.zip,main.blood"),
        ("*.zip", "backup.zip"),
        ("r?port.*", "Report.PDF,report.pdf"),
        ("report !ext:tmp", "Report.PDF,report.pdf"),
        ("zip | blood", "backup.zip,main.blood"),
        ("<zip|blood> !main", "backup.zip"),
        ("\"report (1)\"", "a report (1).tmp"),
        ("straße", "Straße Übung.txt"),
        ("übung", "Straße Übung.txt"),
        ("*ÜBUNG.???", "Straße Übung.txt"),
        ("nothing here", ""),
        ("dm:1970-01-01 ext:zip", "backup.zip"),
        ("dm:today", ""),
    ] {
        assert_eq!(names(&ix, text), want, "{text}");
    }
}

#[test]
fn malformed_queries_say_what_is_wrong() {
    for (text, want) in [
        ("<a", "'<' is never closed"),
        ("a>", "'>' has no matching '<'"),
        ("a |", "a search term is missing"),
        ("| a", "a search term is missing"),
        ("!", "'!' needs a search term"),
        ("\"a", "the quote is never closed"),
        ("regex:(", "the regular expression is not valid"),
        ("size:big", "size: needs a number such as >1gb or 1mb..5mb"),
        ("size:>", "size: needs a value"),
        ("dm:2026-02-30", "dates look like 2026, 2026-12, 2026-12-26, today or yesterday"),
        ("ext:", "ext: needs an extension such as ext:png;jpg"),
        (&"<".repeat(100), "too many nested groups"),
        (&"a ".repeat(400), "the query is too long"),
    ] {
        assert_eq!(why(text), want, "{text}");
    }
}

#[test]
fn empty_index() {
    let ix = Index::new();
    assert_eq!(names(&ix, "a"), "");
    assert_eq!(load(&save(&ix)).unwrap().len(), 0);
    assert_eq!(ix.root(), NONE);
}

#[test]
fn a_stale_search_gives_up() {
    assert!(find_bits(&sample(), &parse("a", T0).unwrap(), &AtomicU64::new(2), 1).is_empty());
}

#[test]
fn renaming_a_directory_moves_its_descendants() {
    let mut ix = sample();
    ix.apply(&[set(row(30, 5, "Work", true, 0))]);
    assert_eq!(one(&ix, 41), r"C:\Work\src\main.blood");
    assert_eq!(ix.live(), 9);
    // Twice in one batch, with a new file inside.
    ix.apply(&[
        set(row(30, 5, "One", true, 0)),
        set(row(60, 30, "new.txt", false, 1)),
        set(row(30, 31, "Two", true, 0)),
        set(row(31, 5, "src", true, 0)),
        set(row(30, 5, "Two", true, 0)),
    ]);
    assert_eq!(one(&ix, 60), r"C:\Two\new.txt");
    assert_eq!(one(&ix, 41), r"C:\src\main.blood");
}

#[test]
fn hard_links_have_a_row_per_name() {
    let mut ix = sample();
    let link = || row(41, 5, "link.blood", false, 500);
    ix.apply(&[Change::Set(vec![row(41, 31, "main.blood", false, 500), link()])]);
    assert_eq!(ix.rows_of(41).len(), 2);
    ix.apply(&[set(link())]);
    assert_eq!(ix.rows_of(41).len(), 1);
    assert_eq!(one(&ix, 41), r"C:\link.blood");
    ix.apply(&[Change::Gone(41)]);
    assert_eq!(ix.find(41), None);
}

#[test]
fn a_file_waits_for_the_folder_it_was_moved_into() {
    let mut ix = sample();
    ix.apply(&[
        set(row(41, 71, "main.blood", false, 500)),
        set(row(71, 70, "inner", true, 0)),
        set(row(70, 5, "outer", true, 0)),
        set(row(72, 999, "lost", false, 0)),
    ]);
    assert_eq!(one(&ix, 41), r"C:\outer\inner\main.blood");
    // Nobody could open a file whose folder is unknown.
    assert_eq!(ix.find(72), None);
}

#[test]
fn a_reused_record_is_a_new_file() {
    let mut ix = sample();
    ix.apply(&[set(Row { seq: 2, ..row(40, 5, "Report.PDF", false, 1) })]);
    assert_eq!(ix.rows_of(40).len(), 1);
    assert_eq!(one(&ix, 40), r"C:\Report.PDF");
}

#[test]
fn cyclic_parents_do_not_hang() {
    let ix = build(&[row(5, 5, "C:", true, 0), row(10, 11, "a", true, 0), row(11, 10, "b", true, 0)]);
    assert!(!ix.path(1).is_empty());
    assert!(!ix.rooted(1));
    assert_eq!(order_by(&ix, &ix.order, SortBy::Path).len(), 3);
    assert!(ix.live() == 1 && ix.compact().len() == 1);
}

/// What the index must agree with: a plain list of files, searched one by one.
struct Model(Vec<Row>);

impl Model {
    fn at(&self, rec: u32) -> Option<usize> {
        self.0.iter().position(|r| r.rec == rec)
    }

    /// Whether `rec` is `top` or somewhere below it.
    fn under(&self, rec: u32, top: u32) -> bool {
        rec == top || (rec != 5 && self.under(self.0[self.at(rec).unwrap()].parent, top))
    }

    fn path(&self, rec: u32) -> String {
        let r = &self.0[self.at(rec).unwrap()];
        let name = String::from_utf8_lossy(&r.name);
        if rec == 5 { name.into() } else { format!(r"{}\{name}", self.path(r.parent)) }
    }
}

fn rec_of(c: &Change) -> u32 {
    match c {
        Change::Gone(rec) | Change::Taken { rec, .. } => *rec,
        Change::Set(rows) => rows[0].rec,
    }
}

#[test]
fn random_edits_saving_and_searching_agree_with_a_plain_list() {
    many(|_, t| {
        let mut m = Model(vec![row(5, 5, "C:", true, 0)]);
        for i in 0..1 + t.pick(40) {
            let up = if i > 0 && t.flip(2) { 10 + t.pick(i) as u32 } else { 5 };
            m.0.push(row(10 + i as u32, up, &random_name(t), true, t.pick(100) as u64));
        }
        let mut ix = build(&m.0);
        let mut next = 2;
        for _ in 0..t.pick(5) {
            let mut batch = Vec::new();
            for _ in 0..t.pick(12) {
                let rec = 10 + t.pick(45) as u32;
                let old = m.at(rec);
                if t.flip(3) {
                    // As on a disk, a folder is emptied before it is deleted.
                    if old.is_none() {
                        continue;
                    }
                    let gone: Vec<u32> = m.0.iter().map(|r| r.rec).filter(|&r| r != 5 && m.under(r, rec)).collect();
                    m.0.retain(|r| !gone.contains(&r.rec));
                    batch.extend(gone.into_iter().map(Change::Gone));
                    continue;
                }
                // A file that isn't there gets a new sequence number, even if the record was used before.
                let mut up = m.0[t.pick(m.0.len())].rec;
                if old.is_some() && m.under(up, rec) {
                    up = 5;
                }
                let seq = old.map_or(next, |i| m.0[i].seq);
                let r = Row { seq, ..row(rec, up, &random_name(t), true, t.pick(100) as u64) };
                next += 1;
                match old {
                    Some(i) => m.0[i] = r.clone(),
                    None => m.0.push(r.clone()),
                }
                batch.push(set(r));
            }
            // The journal is read in one order and looked up as it is now, so order must not matter.
            for i in 0..batch.len() {
                if t.flip(4) && !batch[i + 1..].iter().any(|c| rec_of(c) == rec_of(&batch[i])) {
                    batch.push(batch[i].clone());
                }
            }
            ix.apply(&batch);
            if t.flip(3) {
                ix = load(&save(&ix)).unwrap();
            }
        }
        for want in &m.0 {
            assert_eq!(one(&ix, want.rec), m.path(want.rec));
            let rows = ix.rows_of(want.rec);
            assert_eq!(rows.len(), 1);
            let i = rows[0] as usize;
            assert!(ix.name(i) == want.name && ix.size[i] == want.size);
        }
        assert_eq!(ix.live(), m.0.len());
        assert_eq!(ix.order.iter().filter(|&&r| !ix.is_dead(r as usize)).count(), m.0.len());
        assert_eq!(hits(&ix, "*a"), m.0.iter().filter(|r| wild(&fold_text(&r.name), b"*a")).count());
        assert!(ix.order.windows(2).all(|w| cmp_fold(ix.name(w[0] as usize), ix.name(w[1] as usize)) != Ordering::Greater));
        let needle = random_name(t);
        let text = |r: &Row| lower(&String::from_utf8_lossy(&r.name));
        assert_eq!(hits(&ix, &format!("\"{needle}\"")), m.0.iter().filter(|r| text(r).contains(&lower(&needle))).count());
    });
}

#[test]
fn a_damaged_or_cut_index_file_is_refused_never_trusted() {
    let good = save(&sample());
    assert_eq!(load(&good).unwrap().len(), 9);
    for i in 0..good.len() {
        let mut bad = good.clone();
        bad[i] ^= 0x41;
        assert!(load(&bad).is_err());
        assert!(load(&good[..i]).is_err());
    }
}

#[test]
fn the_fast_scan_agrees_with_a_slow_one_across_chunk_and_vector_edges() {
    let mut b = Builder::new();
    let _ = b.add(5, 1, 5, F_DIR, 0, 0, b"C:");
    for i in 0..40_000u32 {
        let _ = b.add(100 + i, 1, 5, 0, i.into(), i, format!("File_{}_{}.TXT", i * 7919, i % 13).as_bytes());
    }
    let ix = b.finish();
    for needle in ["1", "99", "_7.t", "file_", "txt", "5_12.txt", "file_0_0.txt"] {
        // Every name ends in .TXT, so the suffix search has to agree with a plain one too.
        let tail = format!("*{needle}");
        assert_eq!(hits(&ix, &tail), (0..ix.len()).filter(|&i| wild(ix.name(i), tail.as_bytes())).count(), "{tail}");
        let slow = (0..ix.len()).filter(|&i| crate::search::has(ix.name(i), needle.as_bytes())).count();
        assert_eq!(hits(&ix, needle), slow, "{needle}");
    }
}

#[test]
fn size_and_path_orders() {
    let ix = sample();
    let by = order_by(&ix, &ix.order, SortBy::Size);
    assert_eq!(ix.path(by[by.len() - 1] as usize), r"C:\backup.zip");
    let mut last = String::new();
    for r in order_by(&ix, &ix.order, SortBy::Path) {
        let path = lower(&ix.path(r as usize));
        let dir = path.rsplit_once('\\').map_or("", |p| p.0).to_owned();
        assert!(last <= dir);
        last = dir;
    }
}

#[test]
fn folding_an_owned_buffer_agrees_with_folding_a_borrowed_view() {
    for name in ["REPORT.TXT", "ÄBC.İ", "ΟΔΟΣ", "ẞ", "Iİ.TXT", "mixed CASE_123"] {
        assert_eq!(fold_owned(name.into()), fold_text(name.as_bytes()));
    }
    for raw in [[0xED, 0xA0, 0x80], [0xFF, 0xC0, 0xFE]] {
        let bytes = ["Aẞ".as_bytes(), &raw, b"bC"].concat();
        assert_eq!(fold_owned(bytes.clone()), fold_text(&bytes));
    }
}

#[test]
fn path_terms_agree_with_searching_every_full_path() {
    many(|_, t| {
        let mut rows = vec![row(5, 5, "C:", true, 0)];
        for i in 0..2 + t.pick(30) {
            let up = if i > 0 && t.pick(4) > 0 { 10 + t.pick(i) as u32 } else { 5 };
            rows.push(row(10 + i as u32, up, &random_name(t), true, 0));
        }
        let ix = build(&rows);
        // A piece of a real path, so that most searches find something, with or without separators.
        let whole = fold_text(ix.path(t.pick(ix.len())).as_bytes());
        let from = t.pick(whole.len());
        let to = from + 1 + t.pick(whole.len() - from);
        let Ok(text) = std::str::from_utf8(&whole[from..to]) else { return };
        let want = (0..ix.len()).filter(|&i| lower(&ix.path(i)).contains(text)).count();
        assert_eq!(hits(&ix, &format!("path:\"{text}\"")), want);
    });
}

#[test]
fn parents_are_found_among_records_far_apart() {
    // Too far for a table with a place for each number.
    let ix = build(&[
        row(5, 5, "C:", true, 0),
        row(40, 90_000_000, "a.txt", false, 1),
        row(41, 50, "in a file", false, 1),
        row(42, 89_999_999, "in nothing", false, 1),
        row(43, 99_000_000, "beyond", false, 1),
        row(50, 5, "file", false, 1),
        row(80_000_000, 5, "up", true, 0),
        row(90_000_000, 80_000_000, "far", true, 0),
    ]);
    assert_eq!(one(&ix, 40), r"C:\up\far\a.txt");
    assert!([41, 42, 43].iter().all(|&rec| ix.find(rec).is_none()));
    assert_eq!(ix.live(), 5);
}

#[test]
fn a_chain_of_folders_ends_at_the_deepest_one_allowed() {
    let n = MAX_DEPTH as u32 + 2;
    // Each below the one before it, and then the other way round, where one walk goes all the way.
    let down: Vec<u32> = (0..n).map(|i| if i == 0 { NONE } else { i - 1 }).collect();
    let up: Vec<u32> = (0..n).map(|i| if i == n - 1 { NONE } else { i + 1 }).collect();
    let (down, mut up) = (depths(&down, 0), depths(&up, n - 1));
    up.reverse();
    for d in [down, up] {
        assert_eq!((d[0], d[MAX_DEPTH - 1]), (1, MAX_DEPTH as u16));
        assert!(d[MAX_DEPTH..].iter().all(|&x| x == LOOSE));
    }
}

#[test]
fn one_of_two_links_can_move_or_get_another_name() {
    let both = |a: Row, b: Row| Change::Set(vec![a, b]);
    let first = || row(41, 31, "main.blood", false, 500);
    for (was, now, path) in [
        // The name stays, and the folder doesn't.
        (row(41, 5, "x", false, 500), row(41, 30, "x", false, 500), r"C:\Projects\x"),
        // The folder stays, and the name doesn't.
        (row(41, 5, "x", false, 500), row(41, 5, "y", false, 500), r"C:\y"),
    ] {
        let mut ix = sample();
        ix.apply(&[both(first(), was)]);
        ix.apply(&[both(first(), now)]);
        let mut paths: Vec<String> = ix.rows_of(41).iter().map(|&r| ix.path(r as usize)).collect();
        paths.sort();
        let mut want = [r"C:\Projects\src\main.blood", path];
        want.sort();
        assert_eq!(paths, want);
    }
}

#[test]
fn a_record_without_a_number_is_refused_and_never_loaded() {
    let mut b = Builder::new();
    assert!(b.add(5, 5, 5, F_DIR, 0, 0, b"C:") && !b.add(NONE, 1, 5, 0, 1, 1, b"none") && b.add(NONE - 1, 1, 5, 0, 1, 1, b"last"));
    let mut ix = b.finish();
    assert!(load(&save(&ix)).is_ok());
    ix.rec[1] = NONE;
    assert!(load(&save(&ix)).is_err());
}
