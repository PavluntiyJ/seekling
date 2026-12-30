use super::*;

#[test]
fn extended_query_modifiers_and_structural_filters() {
    let ix = table(&[
        (5, 5, F_DIR, 0, 10, "C:"),
        (10, 5, F_DIR, 0, 10, "Projects"),
        (11, 10, F_DIR, 0, 10, "empty_dir"),
        (12, 10, F_DIR, 0, 10, "sub"),
        (13, 10, 0, 100, 100, "hello_world.txt"),
        (14, 12, F_HIDDEN, 100, 100, "hello_world.md"),
        (15, 12, F_SYSTEM, 50_000, 200, "hello2.txt"),
        (16, 5, 0, 0, 300, "top.log"),
    ]);
    for (text, want) in [
        ("startwith:hello", 3),
        ("endwith:.txt", 2),
        ("wfn:top.log", 1),
        ("wholeword:hello", 2),
        ("ww:world", 2),
        ("root:", 3),
        ("empty:", 1),
        ("infolder:projects", 5),
        ("parent:projects", 3),
        (r"parent:c:\projects\sub", 2),
        ("parents:1", 2),
        ("parents:2", 3),
        ("parents:>=3", 2),
        ("len:7", 1),
        ("len:>10", 2),
        ("attrib:H", 1),
        ("attrib:S", 1),
        ("attrib:D!H", 4),
        ("size:empty", 1),
        ("size:tiny", 2),
        ("size:small", 1),
        ("filelist:top.log|hello2.txt", 2),
        ("filelist:TOP.LOG;hello*.txt", 3),
        (r"filelist:*\sub\*.txt;c:\t*", 2),
        (r"filelist:c:\projects\sub\hello2.txt", 1),
        ("filelistfilename:WORK.efu", 8),
        ("filelistfilename:other.efu", 0),
        // Written out, characters mean only themselves.
        ("hello#95:world", 2),
        ("&#x74:op.log", 1),
        ("&quot:hello&quot:", 0),
        ("hello&vert:top", 0),
        ("hello|top", 4),
    ] {
        let q = parse(text, T0).unwrap();
        let found = find_bits_in(&ix, &q, br"c:\lists\work.efu", &AtomicU64::new(1), 1);
        assert_eq!(count_bits(&found), want, "{text}");
    }
}

#[test]
fn extended_content_encodings_and_dupe_flags() {
    let q = parse("utf8content:abc utf16becontent:def ansicontent:ghi count:25", T0).unwrap();
    assert_eq!(q.limit, 25);
    let encodings: Vec<_> = q.late.iter().map(|l| if let Ask::Content { enc, .. } = l.ask { Some(enc) } else { None }).collect();
    assert_eq!(encodings, [Some(Encoding::Utf8), Some(Encoding::Utf16Be), Some(Encoding::Ansi)]);

    let be = Needle::for_encoding(b"Ab", Encoding::Utf16Be);
    assert!(be.found(&[0x00, 0x41, 0x00, 0x62]) && be.found(&[0x00, 0x61, 0x00, 0x42]));
    assert!(!be.found(&[0x41, 0x00, 0x62, 0x00]));

    assert_eq!(parse("dmdupe: namepartdupe: attribdupe:", T0).unwrap().dupe, SAME_MODIFIED | SAME_NAME_PART | SAME_ATTRIB);

    let ix = table(&[
        (5, 5, F_DIR, 0, 0, "C:"),
        (20, 5, 0, 1, 50, "doc.txt"),
        (21, 5, 0, 2, 50, "doc.pdf"),
        (22, 5, F_HIDDEN, 3, 90, "other.bin"),
    ]);
    for how in [SAME_NAME_PART, SAME_MODIFIED, SAME_ATTRIB] {
        let keys = [20, 21, 22].map(|r| ix.twin_key(at(&ix, r), how));
        assert_eq!(twins(&keys), [true, true, false]);
    }
}

#[test]
fn named_size_ranges() {
    const KB: u64 = 1024;
    for (name, want) in [
        ("empty", (0, 0)),
        ("tiny", (1, 10 * KB)),
        ("small", (10 * KB + 1, 100 * KB)),
        ("medium", (100 * KB + 1, KB * KB)),
        ("large", (KB * KB + 1, 16 * KB * KB)),
        ("huge", (16 * KB * KB + 1, 128 * KB * KB)),
        ("gigantic", (128 * KB * KB + 1, u64::MAX)),
    ] {
        assert_eq!(size_range("", name), Ok(want), "{name}");
    }
}

#[test]
fn characters_that_are_written_out_dont_spoil_other_words() {
    for (text, want) in [
        ("content:&lt:div&gt:", "<div>"),
        ("content:lt:div", "<div"),
        ("content:default:", "default:"),
        ("content:result:x", "result:x"),
        ("content:a&sp:b", "a b"),
        ("content:sp:", "sp:"),
        ("content:#60:", "<"),
        ("content:&#x416:", "Ж"),
        ("content:c#5", "c#5"),
        ("content:#0:", "#0:"),
        ("content:#xD800:", "#xD800:"),
        ("content:#99999999:", "#99999999:"),
        ("content:R&D", "R&D"),
        ("content:\"&lt:\"", "&lt:"),
        ("content:&", "&"),
        ("content:#", "#"),
    ] {
        let q = parse(text, ZERO).unwrap();
        assert_eq!(q.late[0].ask, Ask::Content { text: want.into(), enc: Encoding::Auto }, "{text}");
    }
    // Numbers in names are far more common than character codes.
    assert_eq!(parse("#12", ZERO).unwrap().leaves, [Leaf::Name { text: b"#12".into(), ascii: true }]);
    assert!(is_word("lt:") && is_word("filelistfilename:") && !is_word("work:"));
}

#[test]
fn a_limit_and_a_word_that_is_one_letter_too_long() {
    assert_eq!(parse("count:3 count:9", ZERO).unwrap().limit, 3);
    for bad in [
        "count:",
        "count:0",
        "count:x",
        "len:",
        "len:x",
        "len:1..2..3",
        "parents:<",
        "attrib:",
        "attrib:q",
        "attrib:D!",
        "attrib:H!H",
        "attrib:!hh",
        "filelist:",
        "filelist:;",
        "startwith:",
        "endwith:",
        "ww:",
        "infolder:",
        "parent:",
        "filelistfilename:",
        "utf8content:",
        "len:99999999999999999999999",
    ] {
        assert!(parse(bad, ZERO).is_err(), "{bad}");
    }
}

fn counts(ix: &Index, cases: &[(&str, usize)]) {
    for &(text, want) in cases {
        assert_eq!(hits(ix, text), want, "{text}");
    }
}

/// A drive or share with these folders and files, each given as record, parent, name and whether it is a folder.
fn drive(root: &str, rows: &[(u32, u32, &str, bool)]) -> Index {
    let mut all = vec![(5, 5, F_DIR, 0, 0, root)];
    all.extend(rows.iter().map(|&(rec, up, name, dir)| (rec, up, if dir { F_DIR } else { 0 }, 1, 1, name)));
    table(&all)
}

#[test]
fn infolder_takes_whole_folder_names_at_any_depth_below_them() {
    let ix = drive(
        "C:",
        &[
            // A child can have a lower record than its folder.
            (8, 40, "low.txt", false),
            (10, 5, "src", true),
            (11, 10, "a.txt", false),
            (12, 10, "deep", true),
            (13, 12, "er", true),
            (14, 13, "d.txt", false),
            (20, 5, "src_backup", true),
            (21, 20, "b.txt", false),
            (30, 5, "mysrc", true),
            (31, 30, "c.txt", false),
            (40, 5, "proj", true),
            (41, 40, "src", true),
            (42, 41, "e.txt", false),
            (50, 5, "Проект", true),
            (51, 50, "f.txt", false),
        ],
    );
    counts(
        &ix,
        &[
            (r"infolder:C:\src", 4),
            ("infolder:c:/SRC/", 4),
            (r"infolder:C:\src\\", 4),
            // The folder `proj\src` is one named `src` too.
            ("infolder:src", 5),
            (r"infolder:\src", 5),
            (r"infolder:proj\src", 1),
            (r"infolder:\proj\src\", 1),
            (r"infolder:roj\src", 0),
            (r"infolder:proj\sr", 0),
            ("infolder:sr", 0),
            ("infolder:rc", 0),
            (r"infolder::\src", 0),
            (r"infolder:src\deep", 2),
            (r"infolder:C:\src\deep\er", 1),
            ("infolder:ПРОЕКТ", 1),
            (r"infolder:C:\проект", 1),
            ("infolder:C:", 15),
            (r"infolder:C:\", 15),
            ("infolder:D:", 0),
            ("infolder:a.txt", 0),
            (r"!infolder:C:\src", 12),
        ],
    );
    // A share is one name with separators in it, and so is the root of a folder index.
    counts(
        &drive(r"\\srv\share", &[(10, 5, "dir", true), (11, 10, "y.txt", false)]),
        &[
            (r"infolder:\\srv\share", 2),
            (r"infolder:\\SRV\share\", 2),
            (r"infolder:\\srv", 2),
            ("infolder:share", 2),
            (r"infolder:share\dir", 1),
            (r"infolder:\\srv\share\dir", 1),
            (r"infolder:\\srv\sha", 0),
            ("infolder:hare", 0),
        ],
    );
    counts(
        &drive(r"D:\data", &[(10, 5, "dir", true), (11, 10, "y.txt", false)]),
        &[("infolder:D:", 2), (r"infolder:D:\data", 2), (r"infolder:data\dir", 1), (r"infolder:D:\dat", 0), ("infolder:dir", 1)],
    );
}

#[test]
fn a_path_from_the_top_of_linux_is_only_there() {
    let ix = drive(
        "\\",
        &[
            (10, 5, "usr", true),
            (11, 10, "share", true),
            (12, 11, "a", false),
            (20, 5, "home", true),
            (21, 20, "usr", true),
            (22, 21, "share", true),
            (23, 22, "b", false),
            (30, 5, "top", false),
        ],
    );
    counts(
        &ix,
        &[
            ("parent:/", 3),
            ("parent:/usr", 1),
            ("parent:usr", 2),
            ("infolder:/", 8),
            ("infolder:/usr/share", 1),
            ("infolder:/usr/", 2),
            ("infolder:/share", 0),
            ("infolder:usr/share", 2),
        ],
    );
    counts(&drive("C:", &[(10, 5, "a", false)]), &[("parent:/", 0), (r"parent:C:\", 1)]);
}

#[test]
fn wildcards_that_are_written_out_are_ordinary_characters() {
    let ix = drive("C:", &[(10, 5, "a*b.txt", false), (11, 5, "aXb.txt", false), (12, 5, "what?", false)]);
    counts(&ix, &[("&#42:", 1), ("a&#42:b", 1), ("a*b.txt", 2), ("&#x3f:", 1), ("a*b&amp:c", 0), ("a&#88:b.t?t", 1), ("*&#46:txt", 2)]);
}

#[test]
fn name_is_only_about_the_name() {
    let ix = drive("C:", &[(10, 5, "sub", true), (11, 10, "leaf.txt", false), (12, 5, "sub.txt", false)]);
    counts(&ix, &[("name:sub", 2), ("name:*.txt", 2), (r"name:sub\leaf", 0), (r"sub\leaf", 1), ("name:\"b.t\"", 1)]);
    assert!(parse("name:", T0).is_err());
}

#[test]
fn ww_needs_the_word_to_start_as_well_as_to_end() {
    let ix = drive(
        "C:",
        &[(10, 5, "art", false), (11, 5, "start", false), (12, 5, "my art.txt", false), (13, 5, "artist", false), (14, 5, "Zart", false)],
    );
    counts(&ix, &[("ww:art", 2), ("wholeword:ART", 2)]);
}

#[test]
fn days_are_those_of_the_local_time() {
    // Midnight of 2 January 2026, three hours east of Greenwich.
    let midnight = 1_767_301_200;
    let now = Now { unix: midnight.into(), offset: 10_800 };
    let ix = table(&[(5, 5, F_DIR, 0, 0, "C:"), (10, 5, 0, 1, midnight - 1, "before"), (11, 5, 0, 1, midnight, "after")]);
    for (text, want) in [("dm:2026-01-02", "after"), ("dm:2026-01-01", "before"), ("dm:today", "after"), ("dm:yesterday", "before")] {
        assert_eq!(picked(&ix, &parse(text, now).unwrap()), [want], "{text}");
    }
}

#[test]
fn nothing_is_more_than_the_largest_number() {
    let ix = sample();
    counts(&ix, &[("len:>18446744073709551615", 0), ("len:>=0 file:", 6)]);
}

#[test]
fn each_wildcard_is_one_or_an_ordinary_character_by_itself() {
    let ix = drive(
        "C:",
        &[
            (10, 5, "a*b.txt", false),
            (11, 5, "a?b.txt", false),
            (12, 5, "axb.txt", false),
            (13, 5, "sub", true),
            (14, 13, "a*b.txt", false),
        ],
    );
    counts(
        &ix,
        &[
            ("name:a&#42:b.txt", 2),
            ("a&#42:*.txt", 2),
            ("a&#63:*.t?t", 1),
            ("a\"*\"?.txt", 2),
            ("\"a*b\"", 2),
            ("file:a&#42:*", 2),
            ("filelist:a&#42:b.txt", 2),
            ("filelist:a&#63:b.txt", 1),
            ("filelist:\"a*b.txt\"", 2),
            ("filelist:a?b.txt", 4),
            (r"filelist:*\sub\a&#42:b.*", 1),
            (r"sub\a&#42:b", 1),
            ("case:a*b", 2),
        ],
    );
    let marked = |name: &str, pat: &[u8]| wild(name.as_bytes(), pat);
    assert!(
        marked("a*b*c", b"*\0*c") && marked("**", b"\0**") && !marked("ab", b"a\0*b") && !marked("a", b"a\0*") && marked("a*", b"a\0**")
    );
}

#[test]
fn a_limit_is_not_turned_around() {
    assert!(parse("!count:5", ZERO).is_err() && parse("!<a count:5>", ZERO).is_err() && parse("!a count:5", ZERO).is_ok());
    // No name has a slash in it, on any system.
    assert_eq!(hits(&drive(r"\", &[(10, 5, "sub", true), (11, 10, "leaf", false)]), "name:sub/leaf"), 0);
}

#[test]
fn a_query_can_only_be_so_long() {
    assert!(parse(&"a".repeat(65_536), ZERO).is_ok() && parse(&"a".repeat(65_537), ZERO).is_err());
    assert!(parse(&"regex:a ".repeat(16), ZERO).is_ok() && parse(&"regex:a ".repeat(17), ZERO).is_err());
}
