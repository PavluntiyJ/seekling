use super::*;

fn wide(text: &str) -> Vec<u8> {
    text.encode_utf16().flat_map(u16::to_le_bytes).collect()
}

#[test]
fn text_in_a_file_is_found_in_any_case_as_utf8_and_utf16() {
    for (text, hay, want) in [
        ("Hello", "say hELLO there", true),
        ("Привет", "ах, пРИВЕТ!", true),
        ("aab", "xaaab", true),
        ("hello", "hell", false),
        ("é", "É", true),
        ("é", "e", false),
        ("a b", "A B", true),
        ("ß", "Straße", true),
    ] {
        let n = Needle::new(text.as_bytes());
        assert_eq!(n.found(hay.as_bytes()), want, "{text}");
        // At an even place and at an odd one.
        for lead in [&b"\xFF\xFE"[..], b"abc"] {
            assert_eq!(n.found(&[lead, &wide(hay)].concat()), want, "{text}");
        }
        assert!(!n.found(b"") && n.longest >= wide(text).len());
    }
}

#[test]
fn what_only_the_disk_knows_is_put_off() {
    let q = parse("ext:txt content:\"two words\" !dc:today da:2025", T0).unwrap();
    assert_eq!(q.late.iter().map(|l| l.not).collect::<Vec<_>>(), [false, true, false]);
    assert!(matches!(q.late[0].ask, Ask::Content { .. }));
    assert!(matches!(q.late[1].ask, Ask::Created { .. }) && matches!(q.late[2].ask, Ask::Accessed { .. }));
    // A group is fine, but not one that is turned around, and `|` can't be put off.
    for good in ["<a content:b>", "!!content:b", "content:\"a|b\""] {
        assert!(parse(good, T0).is_ok(), "{good}");
    }
    for bad in [
        "content:",
        "a | content:b",
        "<a|b> dupe:",
        "!<content:b>",
        "!<a <dc:today>>",
        "!dupe:",
        "dc:yes",
        "content:1 content:2 content:3 content:4 content:5 content:6 content:7 content:8 content:9",
    ] {
        assert!(parse(bad, T0).is_err(), "{bad}");
    }
}

#[test]
fn terms_that_are_put_off_let_the_right_rows_through() {
    let ix = table(&[(5, 5, F_DIR, 0, 0, "X:"), (20, 5, F_DIR, 0, 0, "dir"), (21, 5, 0, 1, 1, "one"), (22, 5, 0, 1, 1, "two")]);
    // Only files have contents. Dates are for folders too.
    for (text, want) in [
        ("content:x", 2),
        ("!content:x", 2),
        ("!!content:x", 2),
        ("dc:today", 4),
        ("!dc:today", 4),
        ("one !da:today", 1),
        ("dupe:", 2),
        ("sizedupe:o", 2),
        ("dupe:one", 1),
    ] {
        assert_eq!(hits(&ix, text), want, "{text}");
    }
}

#[test]
fn duplicates_share_a_name_a_size_or_both() {
    let files = [("a.txt", 5), ("A.TXT", 5), ("a.txt", 6), ("b.txt", 6), ("É", 1), ("é", 2), ("c", 9)];
    let mut rows = vec![(5, 5, F_DIR, 0, 0, "X:")];
    rows.extend(files.iter().zip(20..).map(|(&(name, size), rec)| (rec, 5, 0, size, 1, name)));
    let ix = table(&rows);
    for (how, want) in [
        (SAME_NAME, [true, true, true, false, true, true, false]),
        (SAME_SIZE, [true, true, true, true, false, false, false]),
        (SAME_NAME | SAME_SIZE, [true, true, false, false, false, false, false]),
    ] {
        let keys: Vec<u64> = (20..27).map(|rec| ix.twin_key(at(&ix, rec), how)).collect();
        assert_eq!(twins(&keys), want);
    }
    assert!(twins(&[]).is_empty());
    assert_eq!(twins(&[7]), [false]);
}
