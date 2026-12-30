use super::*;

#[test]
fn counts_survive_a_round_trip_and_nonsense_is_passed_over() {
    let mut r = Runs::default();
    for p in [r"C:\a.txt", r"C:\Übung.txt", r"c:\A.TXT"] {
        r.add(p);
    }
    assert!(r.news && r.len() == 2);
    assert_eq!([r"C:\A.txt", r"C:\übung.TXT", r"C:\b"].map(|p| r.of(p)), [2, 1, 0]);
    // The one opened last is last.
    assert_eq!(r.text(), "1\tC:\\Übung.txt\n2\tc:\\A.TXT\n");
    let t = Runs::parse(&r.text(), false);
    assert!(t.text() == r.text() && !t.news);
    assert_eq!(Runs::parse("", false).len(), 0);
    let bad = "\n\t\n5\n0\tC:\\zero\n-1\tC:\\less\nx\tC:\\word\n99999999999999999999\tC:\\much\n2000000000\tC:\\more\n3\t\n4\tC:\\good\r\n\u{fffd}";
    assert_eq!(Runs::parse(bad, false).text(), "4\tC:\\good\n");
    let mut full = Runs::parse("1000000000\tC:\\x", false);
    full.add(r"C:\x");
    assert_eq!(full.of(r"C:\x"), 1_000_000_000);
}

#[test]
fn when_there_are_too_many_counts_the_least_used_and_oldest_goes() {
    let mut r = Runs::default();
    r.add(r"C:\old often");
    r.add(r"C:\old often");
    for i in 0..MAX_RUNS {
        r.add(&format!(r"C:\f{i}"));
    }
    assert_eq!(r.len(), MAX_RUNS);
    assert_eq!([r"C:\old often", r"C:\f0", r"C:\f1"].map(|p| r.of(p)), [2, 0, 1]);
    r.clear();
    assert!(r.is_empty() && r.news && r.text().is_empty());
}

#[test]
fn a_count_follows_a_renamed_file_or_folder() {
    let mut r = Runs::parse("3\tC:\\dir\\a.txt\n2\tC:\\dir\n4\tC:\\dirt\\b\n7\tC:\\new\\gone\n5\tC:\\newer\n", false);
    r.moved(r"C:\dir", r"C:\new");
    assert_eq!(r.of(r"C:\newer"), 5);
    r.moved(r"C:\newer", r"C:\dirt\b");
    assert!(r.news);
    assert_eq!(r.text(), "3\tC:\\new\\a.txt\n2\tC:\\new\n5\tC:\\dirt\\b\n");
    assert_eq!([r"C:\new\a.txt", r"C:\dirt\b", r"C:\dir\a.txt", r"C:\new\gone"].map(|p| r.of(p)), [3, 5, 0, 0]);
    r.moved(r"C:\new", r"C:\NEW");
    assert_eq!(r.text(), "3\tC:\\NEW\\a.txt\n2\tC:\\NEW\n5\tC:\\dirt\\b\n");
    r.news = false;
    r.moved(r"C:\nothing", r"C:\else");
    assert!(!r.news);
}

#[test]
fn a_count_that_a_renamed_file_replaced_is_saved_as_gone() {
    // The file that moved was never opened, so only a removal is left to save. The same for a folder.
    for (to, left) in [(r"C:\b.txt", "1\tC:\\dir\\c.txt\n"), (r"C:\dir", "3\tC:\\b.txt\n")] {
        let mut r = Runs::parse("3\tC:\\b.txt\n1\tC:\\dir\\c.txt\n", false);
        r.moved(r"C:\new", to);
        assert_eq!((r.news, &r.text()[..]), (true, left), "{to}");
    }
}

#[test]
fn where_capitals_matter_two_files_that_differ_only_in_them_are_counted_apart() {
    let mut r = Runs::parse("2\t\\d\\File\n", true);
    r.add(r"\d\file");
    assert_eq!((r.len(), r.of(r"\d\File"), r.of(r"\d\file")), (2, 2, 1));
    r.moved(r"\d\file", r"\d\FILE");
    assert_eq!(r.text(), "2\t\\d\\File\n1\t\\d\\FILE\n");
    let ix = table(&[(5, 5, F_DIR, 0, 0, r"\"), (16, 5, F_DIR, 0, 0, "d"), (17, 16, 0, 0, 0, "File"), (18, 16, 0, 0, 0, "file")]);
    assert_eq!(Runs::parse("2\t\\d\\File\n", true).rows(&ix), [(2, 2)]);
    assert_eq!(Runs::parse("2\t\\d\\File\n", false).rows(&ix).len(), 2);
}
