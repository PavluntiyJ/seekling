use super::*;
use crate::rows::*;
use crate::search::search;
use crate::shared::{ByDisk, locate};
use crate::text::{FILTERS, HELP};
use seekling_engine::{Change, SortBy, cmp_fold};
use seekling_native::{MAX_READ, parse, scan};
use std::fs;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, SystemTime};

#[test]
fn results_of_several_drives_come_out_in_one_order() {
    let s = shared(vec![volume("C:", 1, 400), volume("D:", 2, 700), volume("E:", 3, 0)]);
    for sort in [SortBy::Name, SortBy::Size, SortBy::Date, SortBy::Path] {
        let ask = |desc| Ask { sort, desc, ..asking("file") };
        let f = search(&s, &ask(false), false).unwrap();
        assert_eq!((&*f.error, f.rows.len()), ("", 1100));
        let d = s.db();
        for pair in f.rows.windows(2) {
            let ((v, r), (w, t)) = (locate(&f.bases, pair[0]), locate(&f.bases, pair[1]));
            let (a, b) = (&d.vols[v].ix, &d.vols[w].ix);
            let by_name = cmp_fold(a.name(r), b.name(t)).is_le();
            assert!(match sort {
                SortBy::Name => by_name,
                SortBy::Size => a.size[r] <= b.size[t],
                SortBy::Date => a.mtime[r] <= b.mtime[t],
                SortBy::Path => v < w || (v == w && by_name),
            });
        }
        drop(d);
        let mut back = search(&s, &ask(true), false).unwrap().rows;
        back.reverse();
        assert_eq!(back, f.rows);
    }
    // A newer search has started, and a query that is wrong.
    assert!(search(&s, &Ask { mine: 3, ..asking("file") }, false).is_none());
    let bad = search(&s, &Ask { filter: 2, ..asking("regex:(") }, false).unwrap();
    assert!(!bad.error.is_empty() && bad.rows.is_empty());
}

#[test]
fn filters_work_with_every_kind_of_search() {
    let s = shared(vec![volume("C:", 1, 50)]);
    for (filter, text, n) in [(0, "regex:^file", 50), (1, "regex:^file", 0), (1, "regex:^c", 1), (0, "<regex:^c>", 1), (2, "file", 0)] {
        let f = search(&s, &Ask { filter, ..asking(text) }, false).unwrap();
        assert_eq!((&*f.error, f.rows.len()), ("", n), "{text}");
    }
    for f in FILTERS {
        assert!(["", "a | !b", "regex:^a(b|c)>"].iter().all(|text| parse(f.1, text, 0).is_ok()));
    }
}

#[test]
fn hidden_folders_are_left_out_of_the_results_and_come_back() {
    let mut b = Builder::new();
    assert!(b.add(5, 5, 5, F_DIR, 0, 0, b"C:"));
    assert!(b.add(10, 1, 5, F_DIR, 0, 0, b"Cache"));
    assert!(b.add(11, 1, 10, 0, 1, 1, b"one.txt"));
    assert!(b.add(12, 1, 5, 0, 1, 1, b"two.txt"));
    let s = shared(vec![vol("C:", b.finish())]);
    let lists: [&[&str]; 5] = [&[], &["cache"], &[r"c:\CACHE"], &["two.txt", r"c:\ca"], &[]];
    let hits = lists.map(|list| {
        s.db().set_hidden(&strings(list));
        search(&s, &asking(".txt"), false).unwrap().rows.len()
    });
    assert_eq!(hits, [2, 1, 1, 2, 2]);
}

#[test]
fn a_search_asks_the_disk_last() {
    let t = Temp::new();
    let top = t.path();
    fs::create_dir(format!("{top}\\sub")).unwrap();
    for (name, text) in
        [("a.txt", "red apple"), ("b.txt", "green apple"), ("c.md", "red brick"), (r"sub\a.txt", "red sky"), (r"sub\B.TXT", "blue")]
    {
        fs::write(format!("{top}\\{name}"), text).unwrap();
    }
    let ix = scan(&format!("{top}\\"), &top, false, &AtomicBool::new(false)).0.finish();
    let s = shared(vec![vol(&top, ix)]);
    let own = vec![("mine".to_owned(), "ext:md".to_owned())];
    for (text, hits) in [
        ("content:red", Some(3)),
        ("ext:txt content:red", Some(2)),
        ("ext:txt !content:red", Some(2)),
        ("dupe:", Some(4)),
        ("dupe: content:red", Some(2)),
        ("dupe: content:blue", Some(0)),
        ("mine: content:red", Some(1)),
        ("dc:<2020", Some(0)),
        ("content:nothing", Some(0)),
        ("xy:=y", None),
        ("sizedupe: content:apple", Some(0)),
    ] {
        let f = search(&s, &Ask { sort: SortBy::Path, own: own.clone(), ..asking(text) }, true).unwrap();
        assert_eq!(f.error.is_empty().then_some(f.rows.len()), hits, "{text}");
    }
    // Only searches that the index can answer are run again when files change.
    search(&s, &asking("content:red"), true).unwrap();
    assert!(s.db().watch.is_none());
    search(&s, &asking("a.txt"), true).unwrap();
    assert!(s.db().watch.is_some());
    assert!(search(&s, &Ask { mine: 2, ..asking("content:red") }, true).is_none());
}

#[test]
fn no_more_files_are_read_than_one_search_may() {
    let s = shared(vec![volume("1:", 1, 5)]);
    let ask = |most| search(&s, &Ask { most, ..asking("content:x") }, true).unwrap();
    assert!(ask(4).error.starts_with("content: would read 5 files."));
    let f = ask(5);
    assert_eq!((&*f.error, f.rows.len(), MAX_READ, Ask::default().most), ("", 0, 100_000, 100_000));
    let dates = |most| search(&s, &Ask { most, by: Some(ByDisk::Created), ..asking("file") }, true).unwrap();
    assert!(dates(4).error.contains("about 5 files") && dates(5).rows.len() == 5);
}

#[test]
fn results_are_sorted_by_dates_that_only_the_disk_has() {
    let t = Temp::new();
    let dir = t.path();
    // Made in this order, a second and more apart, which the names don't show.
    for name in ["b.txt", "c.txt", "a.txt"] {
        fs::write(format!("{dir}\\{name}"), "x").unwrap();
        std::thread::sleep(Duration::from_millis(1100));
    }
    // Read in another order than they were made.
    for (name, at) in [("c.txt", 1_700_000_000), ("a.txt", 1_600_000_000)] {
        let f = fs::File::options().write(true).open(format!("{dir}\\{name}")).unwrap();
        f.set_times(fs::FileTimes::new().set_accessed(SystemTime::UNIX_EPOCH + Duration::from_secs(at))).unwrap();
    }
    let ix = scan(&format!("{dir}\\"), &dir, false, &AtomicBool::new(false)).0.finish();
    let s = shared(vec![vol(&dir, ix)]);
    for (text, by, desc, names) in [
        ("ext:txt", ByDisk::Created, false, "b.txt c.txt a.txt"),
        ("ext:txt", ByDisk::Created, true, "a.txt c.txt b.txt"),
        ("ext:txt !b", ByDisk::Accessed, false, "a.txt c.txt"),
        ("ext:txt count:1", ByDisk::Created, true, "a.txt"),
    ] {
        let f = search(&s, &Ask { desc, by: Some(by), ..asking(text) }, false).unwrap();
        assert_eq!((&*f.error, &*names_of(&s, &f)), ("", names));
    }
    // Every change would ask the disk again.
    assert!(s.db().watch.is_none());
}

#[test]
fn results_can_be_sorted_by_how_often_they_were_opened_over_several_drives() {
    let drive = |label: &str| {
        let mut b = Builder::new();
        assert!(b.add(5, 5, 5, F_DIR, 0, 0, label.as_bytes()));
        (0..3).for_each(|i| _ = b.add(100 + i, 1, 5, 0, 1, 1, format!("f{i}{}", &label[..1]).as_bytes()));
        vol(label, b.finish())
    };
    let s = shared(vec![drive("C:"), drive("D:")]);
    s.db().runs = seekling_engine::Runs::parse("2\tC:\\f2C\n9\tD:\\f1D\n1\tE:\\f0C\n", false);
    for (text, desc, names) in [
        ("file:", true, "f1D f2C f0C f0D f1C f2D"),
        ("file:", false, "f0C f0D f1C f2D f2C f1D"),
        ("runcount:", true, "f1D f2C"),
        ("file: count:3", true, "f1D f2C f0C"),
        ("file: !runcount:", true, "f0C f0D f1C f2D"),
    ] {
        let f = search(&s, &Ask { desc, by_runs: true, ..asking(text) }, false).unwrap();
        assert_eq!((&*f.error, &*names_of(&s, &f)), ("", names), "{text}");
    }
    // Without the column, `runcount:` works all the same.
    assert_eq!(found(&s, "runcount:>5"), "f1D");
}

#[test]
fn the_helps_example_of_sizes_by_name_finds_both() {
    assert!(HELP.contains("size:tiny | size:huge"));
    let mut b = Builder::new();
    assert!(b.add(5, 5, 5, F_DIR, 0, 0, b"C:"));
    for (rec, size) in [(100, 5), (101, 500_000), (102, 50_000_000)] {
        assert!(b.add(rec, 1, 5, 0, size, 0, b"x"));
    }
    assert_eq!(found(&shared(vec![vol("C:", b.finish())]), "size:tiny | size:huge"), "x x");
}

#[test]
fn a_column_that_is_not_there_does_not_sort() {
    assert!([-1, i32::MIN, 8, 9, i32::MAX].iter().all(|&col| clicked(col, 0, false).is_none()));
    // Another column, the same one again, and those that start downwards.
    for (col, sort, desc, now) in [
        (1, 0, true, (1, false)),
        (1, 1, false, (1, true)),
        (1, 1, true, (1, false)),
        (2, 0, false, (2, true)),
        (4, 0, false, (4, true)),
        (7, 0, false, (7, true)),
        (0, 4, true, (0, false)),
    ] {
        assert_eq!(clicked(col, sort, desc), Some(now));
    }
}

#[test]
fn kinds_of_file_are_remembered_only_so_far() {
    let mut kinds = Default::default();
    for i in 0..MAX_KINDS * 3 {
        let key = format!("e{i}");
        keep_kind(&mut kinds, key.clone(), (7, key.clone()));
        // The one just put in can be read back, as the list does at once.
        assert!(kinds.get(&key) == Some(&(7, key)) && kinds.len() <= MAX_KINDS);
    }
}

#[test]
fn rows_that_came_after_everything_was_selected_are_told_apart() {
    let new = |rows: &[u32], before: &[u32], most| new_rows(rows, before.iter().copied(), most);
    assert_eq!(new(&[4, 900, 2, 7], &[2, 4], 9), Some(vec![1, 3]));
    assert_eq!(new(&[4, 2], &[2, 4, 70_000], 0), Some(vec![]));
    assert_eq!(new(&[64, 0], &[1, 63, 65], 2), Some(vec![0, 1]));
    assert_eq!(new(&[64, 0], &[], 1), None);
    assert_eq!(new(&[], &[1], 0), Some(vec![]));
}

#[test]
fn everything_can_be_selected_again_after_rows_came() {
    let left = |later: &[usize], count, chosen: &[usize]| left_out(later, count, 9, |i| chosen.contains(&i));
    assert_eq!(left(&[], 9, &[]), Some(vec![]));
    assert_eq!(left(&[2, 5], 7, &[]), Some(vec![2, 5]));
    // Ctrl+A once more, or a click on one of them.
    assert_eq!(left(&[2, 5], 9, &[2, 5]), Some(vec![]));
    assert_eq!(left(&[2, 5], 8, &[5]), Some(vec![2]));
    // One of the others was taken out.
    assert_eq!(left(&[2, 5], 6, &[]), None);
    assert_eq!(left(&[], 8, &[]), None);
    assert_eq!(left_out(&[0], 0, 1, |_| false), None);
}

/// `find_rows` done the slow and obvious way.
fn plain_find(rows: &[u32], picked: &[u32], focus: Option<u32>) -> (Vec<usize>, Option<usize>) {
    let keep = (0..rows.len()).filter(|&i| picked.contains(&rows[i])).collect();
    (keep, rows.iter().position(|&r| Some(r) == focus))
}

#[test]
fn selected_and_focused_rows_are_found_again() {
    // A result in no order, with ids far enough apart to share places in the table of bits.
    let rows: Vec<u32> = (0..5000).map(|i| (mix(i) % 3 * 65536 + i) as u32).collect();
    for seed in 0..60 {
        let mut picked: Vec<u32> = Vec::new();
        for k in 0..seed % 7 * 9 {
            let r = mix(seed * 1000 + k);
            // One in four is not in the result.
            let id = rows[r as usize % rows.len()] + if r % 4 == 0 { 65536 * 3 } else { 0 };
            if !picked.contains(&id) {
                picked.push(id);
            }
        }
        let other = rows[mix(seed) as usize % rows.len()] + (seed % 3 / 2 * 65536 * 3) as u32;
        let focus = match seed % 5 {
            0 => None,
            1 if !picked.is_empty() => Some(picked[0]),
            _ => Some(other),
        };
        assert_eq!(find_rows(&rows, &picked, focus), plain_find(&rows, &picked, focus));
    }
    // The focused row is selected too, and comes before the other selected one.
    assert_eq!(find_rows(&[4, 9, 2], &[9, 2], Some(9)), (vec![1, 2], Some(1)));
    assert_eq!(find_rows(&[], &[1], Some(1)), (vec![], None));
}

#[test]
fn only_a_deleted_row_of_the_same_age_counts_as_gone() {
    let mut db = Db::new(vec![volume("C:", 1, 5), volume("D:", 2, 5)]);
    db.age = 4;
    let bases = db.bases();
    let second = db.vols[1].ix.find(102).unwrap() as usize;
    let id = (bases[1] + second) as u32;
    assert!(!db.gone(4, &bases, id));
    db.vols[1].ix.apply(&[Change::Gone(102)]);
    assert!(db.gone(4, &bases, id) && !db.gone(4, &bases, second as u32));
    // Numbers of another age, past the end of a drive, or of a drive that went.
    assert!(!db.gone(3, &bases, id) && !db.gone(4, &bases, id + 1000));
    db.vols.truncate(1);
    assert!(!db.gone(4, &bases, id));
}

#[test]
fn names_come_in_pieces_bold_where_they_were_found() {
    let terms = [(b"port".to_vec(), false)];
    let cut = |name| pieces(name, &terms).into_iter().map(|(t, bold)| if bold { format!("[{t}]") } else { t }).collect::<Vec<_>>();
    assert_eq!(cut("My Report.txt"), ["My Re", "[port]", ".txt"]);
    assert_eq!(cut("port"), ["[port]"]);
    assert!(cut("other").is_empty() && cut("").is_empty());
}
