use super::*;
use std::cmp::Ordering;

/// Rows of the same few names all over, so that many paths differ only somewhere in the middle.
fn tangle(top: &str, seed: u64) -> Index {
    let names = ["a", "A.txt", "b", "ab", "Übung", "a b"];
    let mut rows = vec![(5, 5, F_DIR, 0, 0, top)];
    let mut dirs = vec![5];
    let mut r = seed;
    for i in 0..60 {
        r = mix64(r.wrapping_add(i.into()));
        let dir = r.is_multiple_of(3);
        let up = dirs[(r >> 8) as usize % dirs.len()];
        rows.push((100 + i, up, if dir { F_DIR } else { 0 }, 0, 0, names[(r >> 24) as usize % names.len()]));
        if dir {
            dirs.push(100 + i);
        }
    }
    table(&rows)
}

#[test]
fn the_rows_of_a_path_are_those_that_a_look_at_every_row_finds() {
    for top in ["C:", r"C:\", r"\\server\share\in"] {
        for seed in 0..8 {
            let mut ix = tangle(top, seed);
            ix.apply(&[Change::Gone(120), Change::Gone(130)]);
            for i in 0..ix.len() {
                let path = ix.path(i);
                let same = |k: usize| !ix.is_dead(k) && cmp_fold(ix.path(k).as_bytes(), path.as_bytes()) == Ordering::Equal;
                let want: Vec<u32> = (0..ix.len()).filter(|&k| same(k)).map(|k| k as u32).collect();
                let mut got = ix.rows_at(path.as_bytes());
                got.sort_unstable();
                assert_eq!(got, want, "{path}");
            }
        }
    }
}

#[test]
fn a_path_that_is_not_there_has_no_rows() {
    let ix = tangle("C:", 1);
    for no in ["", r"\", r"C:\", "a", r"\a", r"D:\a", r"CC:\a", "C:a", r"C:\\a", r"C:\zz", r"C:\a\", r"x\C:\a"] {
        assert!(ix.rows_at(no.as_bytes()).is_empty(), "{no}");
    }
    let small = table(&[(5, 5, F_DIR, 0, 0, "C:"), (6, 5, F_DIR, 0, 0, "dir"), (7, 6, 0, 0, 0, "f")]);
    assert_eq!(small.rows_at(br"C:\dir\f").len(), 1);
    assert!(small.rows_at(br"C:xdir\f").is_empty() && small.rows_at(br"D:\dir\f").is_empty());
    assert!(Index::new().rows_at(br"C:\a").is_empty());
    assert_eq!(ix.rows_at(b"c:"), [ix.root()]);
}

#[test]
fn the_most_opened_come_first_and_the_rest_stay_in_name_order() {
    let rows = vec![7, 3, 9, 1, 65543, 4];
    // 65543 shares its bit with 7, and 50 is no result.
    let counted = [(1, 2), (9, 5), (4, 2), (7, 1), (50, 9)];
    assert_eq!(by_runs(rows.clone(), &counted, true), [9, 1, 4, 7, 3, 65543]);
    assert_eq!(by_runs(rows.clone(), &counted, false), [3, 65543, 7, 1, 4, 9]);
    assert_eq!(by_runs(rows.clone(), &[], true), rows);
}

fn opened(text: &str) -> String {
    let ix = table(&[
        (5, 5, F_DIR, 0, 0, "C:"),
        (100, 5, 0, 0, 0, "f0"),
        (101, 5, 0, 0, 0, "f1"),
        (102, 5, 0, 0, 0, "f2"),
        (103, 5, 0, 0, 0, "f3"),
        (104, 5, 0, 0, 0, "f4"),
    ]);
    let mut q = parse(text, ZERO).unwrap();
    for i in 1..4 {
        q.counted.extend(ix.rows_at(format!(r"C:\f{i}").as_bytes()).iter().map(|&r| (r, i * 2)));
    }
    picked(&ix, &q).concat()
}

#[test]
fn runcount_finds_what_was_opened_that_often() {
    for (text, want) in [
        ("runcount:", "f1f2f3"),
        ("!runcount: file:", "f0f4"),
        ("runcount:>2", "f2f3"),
        ("runcount:<=4 file:", "f0f1f2f4"),
        ("runcount:0 file:", "f0f4"),
        ("runcount:3..6", "f2f3"),
        ("runcount:4", "f2"),
        ("<runcount:6 | f0>", "f0f3"),
        ("runcount: f1", "f1"),
    ] {
        assert_eq!(opened(text), want, "{text}");
    }
    for bad in ["runcount:x", "runcount:>", "runcount:-1", "runcount:>1..2"] {
        assert!(why(bad).starts_with("runcount: needs"), "{bad}");
    }
    assert!(asks_runs(&parse("a runcount:", ZERO).unwrap()) && !asks_runs(&parse("runcount", ZERO).unwrap()) && is_word("runcount:"));
}
