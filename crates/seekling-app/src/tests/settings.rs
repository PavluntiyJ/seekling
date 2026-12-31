use super::strings;
use crate::settings::*;
use crate::text::*;
use seekling_engine::{TYPES, release_due, utc_fields};
use seekling_native::NETWORK;

#[test]
fn settings_survive_a_round_trip_and_nonsense_is_passed_over() {
    let mut s = Settings {
        theme: Theme::Dark,
        tray: true,
        hotkey: "ctrl+alt+space".into(),
        x: -8,
        y: 40,
        w: 900,
        h: 600,
        sort: 2,
        desc: true,
        skip: strings(&["D:", "F:"]),
        include: strings(&["F:", "G:"]),
        hide: strings(&[r"C:\a, b", "node_modules"]),
        saved: strings(&["ext:pdf a|b=c", "é"]),
        ..Settings::default()
    };
    s.cols[1] = 333;
    let t = Settings::parse(&s.text());
    assert_eq!(t.text(), s.text());
    assert_eq!((t.skip, t.include, t.hide, t.saved, t.cols), (s.skip, s.include, s.hide, s.saved, s.cols));
    let many: String = (0..300).map(|i| format!("hide=n{i}\nhide=n{i}\nhide=\n")).collect();
    assert_eq!(Settings::parse(&many).hide.len(), 200);
    assert_eq!(Settings::parse("").text(), Settings::default().text());
    let bad = "theme=pink\nskip=1:,::,é:\nw=99999999999999999999\ncols=1,2\nsort=9\nhotkey=space\n=\n==\nskip=nonsense,,\ninclude=1:,é:,all\n\u{fffd}";
    assert_eq!(Settings::parse(bad).text(), Settings::default().text());
}

/// The file that 0.2.1 writes, read and written again.
#[test]
fn the_file_of_an_older_version_stays_as_it_is() {
    let old = "theme=light\ntray=0\nhotkey=win+shift+f12\nx=1\ny=2\nw=3\nh=4\nmax=1\ncols=21,22,23,24,25\nsort=4\ndesc=1\nskip=C:\ninclude=Z:\nhighlight=0\nshow_created=1\nshow_accessed=0\nshow_runs=1\ncount_runs=0\nupdates=1\nchecked=7\ntold=0.2.1\nhide=C:\\x\nfolder=D:\\f\nfilelist=C:\\l.efu\nfilter=work:=a b\nsaved=q\n";
    assert_eq!(Settings::parse(old).text(), old);
}

#[test]
fn shortcuts() {
    assert_eq!(hotkey("ctrl+alt+space"), Some((3, 0x20)));
    assert_eq!(hotkey("Win+Shift+F12"), Some((12, 0x7B)));
    for bad in ["", "f", "ctrl", "ctrl+", "ctrl+a+b", "ctrl+f25", "ctrl+f0", "ctrl+f1+f2", "ctrl+é"] {
        assert_eq!(hotkey(bad), None, "{bad}");
    }
    assert!(HOTKEYS.iter().all(|k| hotkey(k).is_some()));
}

#[test]
fn numbers_people_read() {
    let all = [(0, "0"), (999, "999"), (1000, "1,000"), (2_384_483, "2,384,483")];
    assert!(all.iter().all(|&(n, text)| grouped(n) == text));
    let sizes = [
        (0, "0 B"),
        (1023, "1023 B"),
        (1024, "1.0 KB"),
        (1536, "1.5 KB"),
        (1_048_575, "0.9 MB"),
        (123 * 1024 * 1024, "123 MB"),
        (u64::MAX, "15.9 EB"),
    ];
    for (n, text) in sizes {
        assert_eq!(size_text(n), text);
    }
    let dates = [
        (0, "1970-01-01 00:00"),
        (951_782_399, "2000-02-28 23:59"),
        (951_782_400, "2000-02-29 00:00"),
        (1_798_318_680, "2026-12-26 20:58"),
    ];
    for (unix, text) in dates {
        assert_eq!(date_text(utc_fields(unix)), text);
    }
    assert_eq!(date_text([2026, 1, 4, 9, 7, 5, 3, 0]), "2026-01-09 07:05");
}

#[test]
fn drives_to_skip_are_drive_letters() {
    assert_eq!(Settings::parse("skip=c:, F: ,1:,::").skip, ["C:", "F:"]);
    assert_eq!(Settings::parse("include=g:, f: ,GG:,é:").include, ["G:", "F:"]);
}

#[test]
fn only_what_windows_reads_by_itself_is_native() {
    assert!(!["NTFS", "ntfs", "ReFS", "REFS", "FAT", "FAT32", "fat32", "exFAT", "EXFAT"].into_iter().any(foreign));
    assert!(["Btrfs", "BTRFS", "ext4", "ZFS", "NTFS3", "UDF", ""].into_iter().all(foreign));
}

#[test]
fn a_drive_is_indexed_unless_switched_off_and_an_experimental_one_only_when_switched_on() {
    let (none, f) = (vec![], strings(&["F:"]));
    // What Windows reads itself: `skip` decides and `include` says nothing.
    assert!(wanted("NTFS", "F:", &none, &none) && wanted("NTFS", "F:", &none, &f));
    assert!(!wanted("NTFS", "F:", &f, &none) && !wanted("NTFS", "F:", &f, &f));
    // Experimental: it has to be in `include`, and in both lists it is off.
    assert!(!wanted("Btrfs", "F:", &none, &none) && wanted("Btrfs", "F:", &none, &f));
    assert!(!wanted("Btrfs", "F:", &f, &none) && !wanted("Btrfs", "F:", &f, &f));
    // Another drive's place in a list doesn't count.
    assert!(!wanted("Btrfs", "G:", &none, &f) && wanted("NTFS", "G:", &f, &none));
}

#[test]
fn ticking_a_drive_switches_it_on_in_whichever_list_says_so() {
    let mut s = Settings { skip: strings(&["C:", "F:"]), ..Settings::default() };
    let mut set = |fs: &str, label: &str, on: bool| {
        s.set_drive(fs, label, on);
        (s.skip.join(" "), s.include.join(" "))
    };
    assert_eq!(set("Btrfs", "F:", true), ("C:".into(), "F:".into()));
    assert_eq!(set("Btrfs", "F:", false), ("C:".into(), String::new()));
    assert_eq!(set("NTFS", "C:", true), (String::new(), String::new()));
    assert_eq!(set("NTFS", "C:", false), ("C:".into(), String::new()));
}

#[test]
fn a_network_drive_is_off_until_it_is_switched_on() {
    let mut s = Settings::default();
    assert!(foreign(NETWORK) && !wanted(NETWORK, "Z:", &s.skip, &s.include));
    s.set_drive(NETWORK, "Z:", true);
    assert!(wanted(NETWORK, "Z:", &s.skip, &s.include));
}

#[test]
fn saved_and_recent_searches() {
    let mut list = vec![];
    for q in [" a b ", "c", "  "] {
        toggle_saved(&mut list, q);
    }
    assert_eq!(list, ["a b", "c"]);
    toggle_saved(&mut list, "a b");
    assert_eq!(list, ["c"]);
    (0..100).for_each(|i| toggle_saved(&mut list, &format!("n{i}")));
    assert_eq!(list.len(), MAX_SAVED);
    let mut recent = vec![];
    (0..30).for_each(|i| note_recent(&mut recent, &format!("q{i}")));
    note_recent(&mut recent, "q20");
    note_recent(&mut recent, " ");
    assert_eq!((recent.len(), &*recent[0], &*recent[1], &*recent[19]), (MAX_RECENT, "q20", "q29", "q10"));
    assert_eq!(short("a&b\tc"), "a&&b c");
    assert_eq!(short(&"é".repeat(61)), format!("{}…", "é".repeat(60)));
    assert_eq!(short(&"é".repeat(60)), "é".repeat(60));
}

#[test]
fn a_filter_button_and_its_word_mean_the_same() {
    for (button, kind) in FILTERS[2..].iter().zip(TYPES) {
        assert_eq!(button.1, format!("ext:{}", kind.1));
    }
    assert_eq!((pill_name(1, true), pill_name(1, false)), ("Folders, selected".into(), "Folders".into()));
}

#[test]
fn filters_of_ones_own_are_kept() {
    let own: Vec<_> = [("work", "c|d"), ("loop", "loop: work:")].map(|(a, b)| (a.to_owned(), b.to_owned())).into();
    let s = Settings { own: own.clone(), ..Settings::default() };
    assert_eq!(Settings::parse(&s.text()).own, own);
}

#[test]
fn folders_file_lists_and_the_view_are_kept() {
    let mut s = Settings { highlight: false, show_created: true, show_accessed: true, ..Settings::default() };
    assert!(add_folder(&mut s, r"D:/Work\") && add_folder(&mut s, r"\\server\share") && add_list(&mut s, r"C:\l\a,b.EFU"));
    // Twice, a whole drive, and a server without a share.
    for no in [
        r"d:\work",
        r"D:\",
        "D:",
        "",
        "work",
        r"\\server\",
        r"\\.\C:",
        r"\\?\C:\x",
        r"\\.\PhysicalDrive0",
        r"\\",
        r"\\\a",
        r"1:\x",
        r"D:\a*",
        r"D:\a\..\b",
    ] {
        assert!(!add_folder(&mut s, no), "{no}");
    }
    assert!(!add_list(&mut s, r"c:\L\a,b.efu") && !add_list(&mut s, r"C:\l\a.txt"));
    let t = Settings::parse(&s.text());
    assert_eq!(t.folders, [r"D:\Work", r"\\server\share"]);
    assert_eq!(t.lists, [r"C:\l\a,b.EFU"]);
    assert!(!t.highlight && t.show_created && t.show_accessed);
    let none = Settings::parse("");
    assert!(none.highlight && !none.show_created && !none.show_accessed);
    (0..100).for_each(|i| _ = add_folder(&mut s, &format!(r"D:\f{i}")));
    assert_eq!(s.folders.len(), MAX_FOLDERS);
}

#[test]
fn a_file_list_has_to_be_in_a_real_folder() {
    let mut s = Settings::default();
    // The folder of the first would be a single backslash, and every server would be in it.
    for no in [
        r"\\a.efu",
        r"\\srv\a.efu",
        "a.efu",
        r"\a.efu",
        "C:a.efu",
        "//srv/x/a.efu",
        r"\\?\C:\a.efu",
        r"\\.\C:\a.efu",
        r"\\srv\x\..\a.efu",
        r"\\\x\a.efu",
    ] {
        assert!(!add_list(&mut s, no), "{no}");
    }
    assert!(s.lists.is_empty() && s.shares().is_empty());
    assert!(add_list(&mut s, r"C:\a.efu") && add_list(&mut s, r"\\srv\x\a.efu"));
    assert_eq!(s.shares(), [r"\\srv\x"]);
}

#[test]
fn the_column_of_counts_and_counting_itself_are_settings() {
    let mut s = Settings::parse("");
    assert!(!s.show_runs && s.count_runs);
    (s.show_runs, s.count_runs, s.sort) = (true, false, 7);
    let t = Settings::parse(&s.text());
    assert!(t.show_runs && !t.count_runs && t.sort == 7);
    assert_eq!(Settings::parse("sort=8").sort, 0);
}

#[test]
fn nothing_is_looked_for_until_the_user_says_so_and_then_once_a_day() {
    let s = Settings::parse("theme=dark\n");
    assert!(s.updates.is_none() && !s.text().contains("updates="));
    let due = |on, checked| release_due(on, checked, 20_000);
    assert!(!due(false, 0) && due(true, 0) && !due(true, 20_000) && due(true, 19_999) && due(true, 20_001));
}

#[test]
fn the_answer_about_new_versions_is_kept() {
    let t = Settings::parse(&Settings::parse("updates=1\nchecked=20817\ntold=0.3.0\n").text());
    assert_eq!((t.updates, t.checked, &*t.told), (Some(true), 20817, "0.3.0"));
    assert_eq!(Settings::parse(&Settings::parse("updates=0").text()).updates, Some(false));
    let bad = Settings::parse("updates=yes\nchecked=-4\ntold=0123456789012345678901234567890");
    assert!(bad.updates.is_none() && bad.checked == 0 && bad.told.is_empty());
}
