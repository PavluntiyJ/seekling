//! One test for each rule that a review found broken or untested.
use super::*;
use crate::file::{checksum, save_flat};
use crate::index::fits;
use std::collections::HashSet;

fn as_new(r: Row) -> Row {
    Row { seq: 2, ..r }
}

#[test]
fn record_numbers_reused_within_one_batch() {
    // Two files are deleted; a new folder and a file in it get their numbers, the file the first one.
    let mut ix = build(&[row(5, 5, "C:", true, 0), row(500, 5, "old one.txt", false, 1), row(600, 5, "old two.txt", false, 1)]);
    ix.apply(&[set(as_new(row(600, 500, "leaf.txt", false, 1))), set(as_new(row(500, 5, "d", true, 0)))]);
    assert_eq!((one(&ix, 600), one(&ix, 500), ix.live()), (r"C:\d\leaf.txt".into(), r"C:\d".into(), 3));
    ix.apply(&[set(as_new(row(500, 5, "e", true, 0)))]);
    assert_eq!(one(&ix, 600), r"C:\e\leaf.txt");
}

#[test]
fn a_file_is_never_a_parent() {
    let mut ix = build(&[row(5, 5, "C:", true, 0), row(20, 5, "file", false, 1), row(21, 20, "lost", false, 1)]);
    assert!(ix.live() == 2 && one(&ix, 21) == "none");
    ix.apply(&[set(row(22, 20, "lost too", false, 1))]);
    assert_eq!(one(&ix, 22), "none");
}

#[test]
fn a_new_folder_with_an_old_record_number_starts_empty() {
    let mut ix =
        build(&[row(5, 5, "C:", true, 0), row(30, 5, "old", true, 0), row(31, 30, "in", true, 0), row(40, 31, "orphan.txt", false, 1)]);
    let hits = ix.apply(&[set(as_new(row(30, 5, "new", true, 0)))]);
    assert!(one(&ix, 30) == r"C:\new" && one(&ix, 31) == "none" && one(&ix, 40) == "none");
    assert!(hits.len() == 4 && ix.live() == 2);
    assert_eq!(ix.compact().len(), 2);
    // The same through a deletion that the journal reports without the contents.
    let mut two = sample();
    two.apply(&[Change::Gone(30)]);
    assert!(two.live() == 2 && one(&two, 43) == r"C:\backup.zip");
}

#[test]
fn a_record_taken_over_by_a_file_nobody_can_look_at() {
    let mut ix = sample();
    let was = ix.live();
    // The same file as before, only closed to this user now: it stays.
    assert!(ix.apply(&[Change::Taken { rec: 43, seq: 1 }]).is_empty() && ix.live() == was);
    // The deletion and the new owner arrive together, and only the last counts.
    assert_eq!(ix.apply(&[Change::Gone(43), Change::Taken { rec: 43, seq: 2 }]).len(), 1);
    assert!(one(&ix, 43) == "none" && ix.live() == was - 1);
}

#[test]
fn only_the_last_change_to_a_record_counts() {
    let mut ix = sample();
    ix.apply(&[set(row(41, 5, "a", false, 1)), Change::Gone(41), Change::Gone(43), set(row(43, 30, "b", false, 1)), Change::Set(vec![])]);
    assert!(one(&ix, 41) == "none" && one(&ix, 43) == r"C:\Projects\b");
    // An old deletion must not take along what is in a folder that is there now.
    ix.apply(&[Change::Gone(30), set(row(30, 5, "Projects", true, 0))]);
    assert!(one(&ix, 43) == r"C:\Projects\b" && one(&ix, 31) != "none");
    // Moved to a place nobody knows.
    ix.apply(&[set(row(43, 999, "b", false, 1))]);
    assert_eq!(one(&ix, 43), "none");
}

/// Why a file is refused.
fn why_not(d: &[u8]) -> &'static str {
    load(d).map_or_else(|e| e.why, |_| "accepted")
}

/// Why an index is refused after `change`.
fn refused(mut ix: Index, change: impl Fn(&mut Index)) -> &'static str {
    change(&mut ix);
    why_not(&save_flat(&ix))
}

#[test]
fn an_index_file_with_a_good_checksum_but_bad_contents_is_refused() {
    let bad = |change: &dyn Fn(&mut Index)| refused(sample(), change);
    let row = |rec: u32| at(&sample(), rec);
    assert_eq!(bad(&|_| {}), "accepted");
    assert_eq!(bad(&|ix| ix.parent[row(30)] = row(30) as u32), "bad parent");
    assert_eq!(bad(&|ix| ix.parent[row(30)] = 99), "bad parent");
    assert_eq!(bad(&|ix| ix.parent[row(40)] = row(41) as u32), "a file as a parent");
    // Projects and src hold each other.
    assert_eq!(bad(&|ix| ix.parent[row(30)] = row(31) as u32), "a file outside the root folder");
    assert_eq!(bad(&|ix| ix.parent[row(43)] = NONE), "a file outside the root folder");
    assert_eq!(bad(&|ix| ix.rec[0] = 4), "no root folder");
    assert_eq!(bad(&|ix| ix.flags[row(40)] |= F_DEAD), "dead row");
    assert_eq!(bad(&|ix| ix.rec[3] = 1000), "records out of order");
    assert_eq!(bad(&|ix| ix.order[1] = ix.order[2]), "bad order");
    assert_eq!(bad(&|ix| ix.order.swap(1, 2)), "bad names");
    assert_eq!(bad(&|ix| ix.flags[row(42)] &= !F_WIDE), "bad names");
    assert_eq!(bad(&|ix| ix.flags[row(40)] |= F_WIDE), "bad names");
    let zero = |ix: &mut Index| {
        let mid = ix.off[row(43)] as usize + 3;
        ix.names[mid] = 0;
    };
    assert_eq!(bad(&zero), "bad names");
    assert_eq!(bad(&|ix| ix.off[2] = ix.off[1]), "bad name table");
}

/// Puts the right checksum on a changed file, as anyone can.
fn resum(d: &mut [u8]) {
    let sum = checksum(d);
    d[56..64].copy_from_slice(&sum.to_le_bytes());
}

#[test]
fn no_contents_behind_a_good_checksum_can_crash_the_loader_or_a_search() {
    many(|_, t| {
        let mut d = save(&sample());
        for _ in 0..1 + t.pick(3) {
            let i = 24 + t.pick(d.len() - 24);
            d[i] = t.byte();
        }
        resum(&mut d);
        // Whatever happens to it, a file cut short is refused.
        assert!(load(&d[..d.len() - 1]).is_err());
        if let Ok(mut ix) = load(&d) {
            let root = ix.path(ix.root() as usize);
            assert!((0..ix.len()).all(|i| ix.path(i).starts_with(&root)));
            names(&ix, "path:projects a");
            order_by(&ix, &ix.order, SortBy::Path);
            ix.apply(&[set(row(30, 5, "Work", true, 0)), Change::Gone(31)]);
            assert_eq!(load(&save(&ix)).unwrap().len(), ix.live());
        }
    });
}

#[test]
fn sizes_dates_and_quotes_at_their_edges() {
    let max = u64::MAX;
    for (op, text, want) in [
        ("", "1kb", (1024, 2047)),
        ("", "1mb", (1_048_576, 2_097_151)),
        ("", "1.5mb", (1_572_864, 1_677_720)),
        (">", "10", (11, max)),
        (">=", "10", (10, max)),
        ("<", "10", (0, 9)),
        ("<=", "10", (0, 10)),
        ("=", "1kb", (1024, 1024)),
        ("", "1kb..2kb", (1024, 2048)),
    ] {
        assert_eq!(size_range(op, text), Ok(want), "{op}{text}");
    }
    let day = 1_766_707_200;
    assert_eq!(date_range("", "today", T0), Ok((day, day + 86_399)));
    assert_eq!(date_range("", "yesterday", T0), Ok((day - 86_400, day - 1)));
    // Files without a known date are in no range, however it is written.
    assert_eq!(date_range("<", "2026", T0), date_range("", "..2025", T0));
    assert!(date_range("<", "2026", T0).unwrap().0 == 1 && date_range(">=", "1970", T0).unwrap().0 == 1);
    let ix = build(&[
        row(5, 5, "C:", true, 0),
        row(20, 5, "a.zip", true, 10),
        row(21, 5, "b.zip", false, 0),
        row(22, 5, "a*b", false, 10),
        row(23, 5, "axb", false, 11),
    ]);
    // Windows has no names with a star, but the quotes must still mean plain text.
    for (text, want) in [("ext:zip", "b.zip"), ("size:10", "a*b"), ("size:>10", "axb"), ("\"a*b\"", "a*b"), ("a*b", "a*b,axb")] {
        assert_eq!(names(&ix, text), want, "{text}");
    }
    assert_eq!(why("a\0b"), "a search can't contain a zero character");
}

#[test]
fn patterns_in_groups_and_filters_of_the_programs_own() {
    let ix = sample();
    for (text, want) in [
        ("<regex:^main>", "main.blood"),
        ("<zip | regex:^(main|x)> !tmp", "backup.zip,main.blood"),
        ("regex:(?<x>main)", "main.blood"),
        ("<regex:\"(?<x>main)\">", "main.blood"),
    ] {
        assert_eq!(names(&ix, text), want, "{text}");
    }
    for (filter, text, want) in
        [("folder:", "regex:^s", 1), ("ext:pdf", "regex:(?<x>r)", 2), ("ext:pdf;zip", "a | b", 1), ("folder:", " ", 3), ("", "", 9)]
    {
        assert_eq!(count_bits(&bits(&ix, &parse_both(filter, text, T0).unwrap())), want, "{filter} {text}");
    }
    assert_eq!(parse_both("folder:", "<a", T0).unwrap_err(), BadQuery { at: 0, why: "'<' is never closed".into() });
    // As many as the guide says.
    let many = vec!["a"; 128].join(" ");
    let deep = format!("{}a{}", "<".repeat(32), ">".repeat(32));
    assert_eq!((why(&many), why(&format!("{many} a"))), ("accepted".into(), "the query is too long".into()));
    assert_eq!((why(&deep), why(&format!("<{deep}>"))), ("accepted".into(), "too many nested groups".into()));
}

#[test]
fn letters_outside_ascii_match_in_large_indexes_as_in_small_ones() {
    // U+0130 and U+212A are the only ones whose lower case is ASCII. The last name has half a surrogate pair.
    let mut rows = vec![
        row(5, 5, "C:", true, 0),
        row(10, 5, "\u{130}stanbul.txt", false, 0),
        row(11, 5, "\u{212A}elvin.txt", false, 0),
        row(12, 5, "ΟΔΟΣ", false, 0),
    ];
    rows.push(Row { name: ["Ü".as_bytes(), &[0xED, 0xA0, 0x80], "Ä.txt".as_bytes()].concat(), ..row(13, 5, "", false, 0) });
    for size in [0, 3000] {
        let mut all = rows.clone();
        all.extend((0..size).map(|i| row(100 + i, 5, &format!("x{i}.dat"), false, 0)));
        let ix = build(&all);
        for text in [
            "istanbul",
            "kelvin",
            "kel",
            "stan",
            "*kelvin.txt",
            "*istanbul.txt",
            "\u{130}STANBUL",
            "οδοσ",
            "ü",
            "ä.txt",
            "exact:kelvin.txt",
            "path:kelvin",
        ] {
            assert_eq!(hits(&ix, text), 1, "{text}");
        }
    }
}

#[test]
fn a_change_refreshes_the_results_it_can_affect_and_no_others() {
    let mut ix = sample();
    let hit = |ix: &Index, text: &str, rows: &[u32]| any_match(ix, &parse(text, T0).unwrap(), rows);
    let main = [at(&ix, 41) as u32];
    // Its size and date may have been anything before the change.
    for text in ["main", "ext:blood main", "!zip", "path:x", "", "size:>1gb", "!size:<1gb", "dm:2026 main", "zip filelistfilename:x"] {
        assert!(hit(&ix, text, &main), "{text}");
    }
    for text in ["zip", "!main", "folder:", "zip size:>1gb"] {
        assert!(!hit(&ix, text, &main), "{text}");
    }
    // A renamed folder changes every path below it; a folder that only got a new date does not.
    let same = ix.apply(&[set(row(30, 5, "Projects", true, 0))]);
    assert!(!hit(&ix, "zip", &same));
    let moved = ix.apply(&[set(row(30, 5, "Work", true, 0))]);
    assert!(hit(&ix, "zip", &moved));
}

#[test]
fn old_attributes_are_as_unknown_as_an_old_size() {
    let mut ix = sample();
    let i = at(&ix, 41);
    ix.flags[i] |= F_HIDDEN;
    // It is shown for `attrib:h` and then no longer hidden, which leaves nothing of the old attributes.
    let rows = ix.apply(&[set(row(41, 31, "main.blood", false, 500))]);
    assert_eq!((&rows[..], ix.flags[i] & F_HIDDEN), (&[i as u32][..], 0));
    for (text, want) in [("attrib:h", true), ("!attrib:!h", true), ("main attrib:h", true), ("zip attrib:h", false)] {
        assert_eq!(any_match(&ix, &parse(text, T0).unwrap(), &rows), want, "{text}");
    }
}

/// Any change that alters the results of a query must be noticed.
#[test]
fn no_change_to_the_results_goes_unnoticed() {
    const TEXTS: [&str; 9] =
        ["report", "!report", "size:>100", "!size:>100 a", "ext:pdf | main", "folder:", "dm:1970", "regex:^b", "*.pdf"];
    many(|_, t| {
        let mut ix = sample();
        let text = TEXTS[t.pick(9)];
        let before = names(&ix, text);
        let rec = 40 + t.pick(6) as u32;
        let change = if t.flip(4) { Change::Gone(rec) } else { set(row(rec, 5, &random_name(t), t.flip(3), t.pick(200) as u64)) };
        let hits = ix.apply(&[change]);
        assert!(names(&ix, text) == before || any_match(&ix, &parse(text, T0).unwrap(), &hits));
    });
}

/// A folder of record `rec`, named `name`, in the folder `up`.
fn dir(rec: u32, up: u32, name: &str) -> Change {
    set(row(rec, up, name, true, 0))
}

/// A holds B and D, and files lie in B and further down.
fn nest() -> Index {
    build(&[
        row(5, 5, "C:", true, 0),
        row(30, 5, "A", true, 0),
        row(31, 30, "B", true, 0),
        row(32, 30, "D", true, 0),
        row(33, 32, "E", true, 0),
        row(40, 33, "deep", false, 1),
        row(41, 31, "in B", false, 1),
    ])
}

/// Every live row hangs from the root, and saving would drop none.
fn whole(ix: &Index) -> bool {
    (0..ix.len()).all(|i| ix.is_dead(i) || ix.rooted(i)) && ix.compact().live() == ix.live()
}

#[test]
fn a_folder_is_never_hung_below_itself() {
    // B can't be looked at, or its own move is still to come: A stays, with all that is in it.
    for extra in [Change::Taken { rec: 31, seq: 1 }, Change::Set(vec![])] {
        let mut ix = nest();
        let hits = ix.apply(&[set(Row { mtime: 77, flags: F_DIR | F_HIDDEN, ..row(30, 31, "Ä", true, 0) }), extra]);
        assert!(whole(&ix) && ix.live() == 7 && hits.len() == 1);
        assert!(one(&ix, 30) == r"C:\A" && one(&ix, 31) == r"C:\A\B" && one(&ix, 40) == r"C:\A\D\E\deep");
        // What can be taken over in place is; the mark still fits the old name.
        assert!(ix.mtime[at(&ix, 30)] == 77 && ix.flags[at(&ix, 30)] == F_DIR | F_HIDDEN);
    }
    // Further down, and in itself.
    let mut ix = nest();
    ix.apply(&[dir(30, 33, "A")]);
    ix.apply(&[dir(32, 32, "D")]);
    assert!(whole(&ix) && ix.live() == 7 && one(&ix, 40) == r"C:\A\D\E\deep");
    // A new folder that claims to be in itself has no place at all.
    ix.apply(&[dir(60, 60, "self")]);
    assert!(whole(&ix) && ix.live() == 7 && ix.find(60).is_none());
}

#[test]
fn the_move_out_of_a_folder_may_come_in_a_later_batch_than_the_move_of_that_folder_into_it() {
    let mut ix = nest();
    ix.apply(&[dir(30, 31, "A2"), set(row(42, 30, "new", false, 1))]);
    assert!(whole(&ix) && one(&ix, 42) == r"C:\A\new");
    ix.apply(&[dir(31, 5, "B"), dir(30, 31, "A2")]);
    assert!(whole(&ix) && ix.live() == 8);
    assert!(one(&ix, 40) == r"C:\B\A2\D\E\deep" && one(&ix, 41) == r"C:\B\in B" && one(&ix, 42) == r"C:\B\A2\new");
}

#[test]
fn folders_that_trade_places_within_a_batch_in_any_order() {
    for both in [[dir(31, 5, "B"), dir(30, 31, "A")], [dir(30, 31, "A"), dir(31, 5, "B")]] {
        let mut ix = nest();
        ix.apply(&both);
        assert!(whole(&ix) && ix.live() == 7);
        assert!(one(&ix, 40) == r"C:\B\A\D\E\deep" && one(&ix, 41) == r"C:\B\in B");
    }
    // A\B\C becomes C\A\B, or B\C\A.
    for order in [[0, 1, 2], [0, 2, 1], [1, 0, 2], [1, 2, 0], [2, 0, 1], [2, 1, 0]] {
        for (ups, want) in [([32, 30, 5], [r"C:\C\A", r"C:\C\A\B", r"C:\C"]), ([32, 5, 31], [r"C:\B\C\A", r"C:\B", r"C:\B\C"])] {
            let mut ix = build(&[row(5, 5, "C:", true, 0), row(30, 5, "A", true, 0), row(31, 30, "B", true, 0), row(32, 31, "C", true, 0)]);
            let moves = [dir(30, ups[0], "A"), dir(31, ups[1], "B"), dir(32, ups[2], "C")];
            ix.apply(&order.map(|i: usize| moves[i].clone()));
            assert!(whole(&ix) && ix.live() == 4);
            assert_eq!([30, 31, 32].map(|r| one(&ix, r)), want);
        }
    }
}

#[test]
fn a_folder_moved_into_one_that_was_in_a_deleted_folder() {
    // P leaves X, X goes, and A moves into P.
    let rows = [
        row(5, 5, "C:", true, 0),
        row(30, 5, "A", true, 0),
        row(35, 30, "X", true, 0),
        row(36, 35, "P", true, 0),
        row(40, 30, "f", false, 1),
    ];
    let mut ix = build(&rows);
    ix.apply(&[Change::Gone(35), dir(30, 36, "A"), dir(36, 5, "P")]);
    assert!(whole(&ix) && one(&ix, 40) == r"C:\P\A\f");
    // With P's move unknown it goes with X, and A must not go after it.
    ix = build(&rows);
    ix.apply(&[Change::Gone(35), dir(30, 36, "A")]);
    assert!(whole(&ix) && one(&ix, 40) == r"C:\A\f" && ix.find(36).is_none());
}

#[derive(Clone)]
struct Spot {
    rec: u32,
    up: u32,
    dir: bool,
    name: String,
}

fn spot(spots: &[Spot], rec: u32) -> &Spot {
    spots.iter().find(|s| s.rec == rec).unwrap()
}

/// Whether `rec` is `top` or somewhere below it.
fn below(spots: &[Spot], rec: u32, top: u32) -> bool {
    rec == top || (rec != 5 && below(spots, spot(spots, rec).up, top))
}

fn path_of(spots: &[Spot], rec: u32) -> String {
    if rec == 5 {
        return "C:".into();
    }
    let s = spot(spots, rec);
    format!(r"{}\{}", path_of(spots, s.up), s.name)
}

fn news(s: &Spot) -> Row {
    row(s.rec, s.up, &s.name, s.dir, 0)
}

/// Puts `c` anywhere in the batch.
fn add_anywhere(t: &mut Tape, batch: &mut Vec<Change>, c: Change) {
    batch.push(c);
    let (i, last) = (t.pick(batch.len()), batch.len() - 1);
    batch.swap(i, last);
}

#[test]
fn folder_moves_that_arrive_late_or_not_at_all_never_cut_a_file_off() {
    many(|_, t| {
        let folders = 2 + t.pick(6);
        let mut spots: Vec<Spot> = Vec::new();
        for i in 0..folders + 6 {
            let up = if i > 0 && t.pick(4) > 0 { 10 + t.pick(i.min(folders)) as u32 } else { 5 };
            spots.push(Spot { rec: 10 + i as u32, up, dir: i < folders, name: format!("n{i}") });
        }
        let mut rows = vec![row(5, 5, "C:", true, 0)];
        rows.extend(spots.iter().map(news));
        let mut ix = build(&rows);
        let mut moved = HashSet::new();
        for round in 0..1 + t.pick(6) {
            // Mostly folders, so that one move often depends on another.
            for k in 0..t.pick(8) {
                let i = if t.pick(5) > 0 { t.pick(folders) } else { t.pick(spots.len()) };
                let up = if t.flip(4) { 5 } else { 10 + t.pick(folders) as u32 };
                // The disk itself has no loops.
                if up != 5 && below(&spots, up, spots[i].rec) {
                    continue;
                }
                spots[i].up = up;
                spots[i].name = format!("m{round}_{k}");
                moved.insert(spots[i].rec);
            }
            // Each change is read, held back, or about a file this user may no longer open.
            let mut batch = Vec::new();
            for s in spots.iter().filter(|s| moved.contains(&s.rec)) {
                match t.pick(4) {
                    0 => batch.push(Change::Taken { rec: s.rec, seq: 1 }),
                    3 => add_anywhere(t, &mut batch, set(news(s))),
                    _ => {}
                }
            }
            ix.apply(&batch);
            assert!(whole(&ix) && ix.live() == spots.len() + 1);
        }
        // Once all has arrived, in whatever order, the index says what the disk says.
        let mut batch = Vec::new();
        for s in spots.iter().filter(|s| moved.contains(&s.rec)) {
            add_anywhere(t, &mut batch, set(news(s)));
        }
        ix.apply(&batch);
        assert!(whole(&ix) && ix.live() == spots.len() + 1);
        for s in &spots {
            assert_eq!(one(&ix, s.rec), path_of(&spots, s.rec));
        }
    });
}

#[test]
fn renaming_the_folder_of_a_hard_linked_file_leaves_its_rows_be() {
    let mut ix = sample();
    let links = Change::Set(vec![row(41, 31, "main.blood", false, 500), row(41, 5, "link.blood", false, 500)]);
    ix.apply(std::slice::from_ref(&links));
    let before = ix.len();
    let kept = ix.rows_of(41);
    ix.apply(&[dir(31, 30, "source"), links]);
    // Only the folder has a new row.
    assert_eq!((ix.len(), ix.rows_of(41)), (before + 1, kept));
    assert!(whole(&ix) && one(&ix, 31) == r"C:\Projects\source");
}

#[test]
fn a_row_beyond_the_32_bit_numbers_is_refused() {
    // Too many rows to make in a test, so the rule that both ways of adding one go by is asked.
    assert!(fits(0xFFFF_FFEF, 0, 1) && !fits(0xFFFF_FFF0, 0, 1));
    assert!(fits(0, 0xFFFF_FFFC, 1) && !fits(0, 0xFFFF_FFFD, 1));
}

#[test]
fn names_no_file_can_have_are_refused() {
    // A drive with one file, of this name.
    let holding = |name: &str| refused(build(&[row(5, 5, "C:", true, 0), row(20, 5, name, false, 1)]), |_| {});
    for name in ["", ".", ".."] {
        assert_eq!(holding(name), "bad names");
    }
    // Odd ones that there can be. Linux can put the separators of Windows in a name.
    for name in ["...", ".a", "a.", " ", r"a\b", "a/b", r"\", "/"] {
        assert_eq!(holding(name), "accepted", "{name}");
    }
}

#[test]
fn an_index_file_with_more_after_its_columns_is_refused() {
    let mut d = save(&sample());
    d.push(0);
    resum(&mut d);
    assert_eq!(why_not(&d), "the file is cut short");
}

#[test]
fn counts_that_no_index_can_have_are_refused_before_anything_is_sized_by_them() {
    // The offsets of the row count, the name bytes and the order rows in the header.
    for counts in
        [&[(32, 0xFFFF_FFF0u64), (48, 0xFFFF_FFF0)][..], &[(40, 0xFFFF_FFFF)], &[(32, u64::MAX), (48, u64::MAX)], &[(40, u64::MAX)]]
    {
        let mut d = save(&sample());
        for &(at, n) in counts {
            d[at..at + 8].copy_from_slice(&n.to_le_bytes());
        }
        resum(&mut d);
        assert_eq!(why_not(&d), "bad counts");
    }
}
