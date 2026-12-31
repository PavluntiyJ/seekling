use super::*;
use crate::text::{fold_into, fold_text, lower};

#[test]
fn rare_matches_agree_with_a_walk_in_name_order_across_chunks_and_edits() {
    let mut b = Builder::new();
    let _ = b.add(5, 1, 5, F_DIR, 0, 0, b"X:");
    for i in 1..33_000 {
        let name = match i {
            1 => "Z_rare",
            16_383 => "A_rare",
            16_384 | 32_999 => "a_rare",
            32_767 => "z_rare",
            _ => "other",
        };
        let _ = b.add(100 + i, 1, 5, 0, 0, 0, name.as_bytes());
    }
    let mut ix = b.finish();
    assert_eq!(names(&ix, "rare"), "A_rare,a_rare,a_rare,Z_rare,z_rare");
    assert_eq!(names(&ix, "exact:a_rare"), "A_rare,a_rare,a_rare");
    ix.apply(&[Change::Gone(16_483), set(row(101, 5, "a_RARE", false, 0))]);
    assert_eq!(names(&ix, "rare"), "a_rare,a_rare,a_RARE,z_rare");
    assert_eq!(names(&ix, "exact:a_rare"), "a_rare,a_rare,a_RARE");
    assert_eq!(names(&ix, "exact:missing"), "");
    assert_eq!(names(&ix, "exact:zzz"), "");
    let stamp = AtomicU64::new(1);
    let found = bits(&ix, &parse("rare", T0).unwrap());
    assert!(pick(&found, &ix, count_bits(&found), &stamp, 2).is_empty());
    assert!(find_bits(&ix, &parse("path:rare", T0).unwrap(), &stamp, 2).is_empty());
}

#[test]
fn folder_marks_agree_with_complete_paths_after_moving_a_parent() {
    let mut ix = build(&[
        row(5, 5, "X:", true, 0),
        row(50, 5, "AB", true, 0),
        row(20, 50, "ДАННЫЕ", true, 0),
        row(10, 20, "sub", true, 0),
        row(9, 10, "x", false, 0),
        row(8, 50, "дано", false, 0),
    ]);
    for part in ["AB", "CD"] {
        ix.apply(&[set(row(50, 5, part, true, 0))]);
        for term in ["ab", r"b\дан", r"d\да", r"\", r"\д", r"е\", r"x:\", r"данные\s", r"ab\данные\sub", r"sub\x"] {
            let found = bits(&ix, &parse(&format!("path:{term}"), T0).unwrap());
            for i in 0..ix.len() {
                assert_eq!(has(&found, i), !ix.is_dead(i) && lower(&ix.path(i)).contains(term), "{term}, {}", ix.path(i));
            }
        }
    }
    assert_eq!(names(&ix, "path:д !path:sub"), "ДАННЫЕ,дано");
}

#[test]
fn a_path_term_finds_what_is_in_the_name_of_a_root() {
    for root in [r"D:\Projects\App", r"\\Server\Share", "C:", r"D:\ДАННЫЕ\app", "\\"] {
        let ix = build(&[
            row(5, 5, root, true, 0),
            row(10, 5, "Src", true, 0),
            row(11, 10, "app", true, 0),
            row(12, 11, "share.txt", false, 0),
            row(13, 5, "Server", false, 0),
        ]);
        for term in [
            "app",
            "a",
            "\\",
            r"projects\app",
            r"projects\app\",
            r"projects\app\s",
            r"d:\projects\app\src",
            r"cts\a",
            r"app\src",
            r"\\server\share",
            r"server\share",
            r"server\share\",
            r"server\share\src\app",
            r"er\sh",
            "c:\\",
            r"c:\src",
            r"\src",
            r"app\share",
            r"данные\app",
            r"ные\a",
            "данные",
            r"\src\app\s",
        ] {
            let found = bits(&ix, &parse(&format!("path:{term}"), T0).unwrap());
            for i in 0..ix.len() {
                assert_eq!(has(&found, i), lower(&ix.path(i)).contains(term), "{term}, {}", ix.path(i));
            }
        }
    }
}

#[test]
fn reusing_a_lowercase_buffer_preserves_irregular_unicode_and_malformed_names() {
    let mut buf = Vec::new();
    let mut check = |bytes: &[u8]| {
        fold_into(bytes, &mut buf);
        assert_eq!(buf, fold_text(bytes));
    };
    for name in ["İK", "Ёж😀", "ΣÜ", "abc", ""] {
        check(name.as_bytes());
    }
    for raw in [[0xED, 0xA0, 0x80], [0xFF, 0xC0, 0xFE]] {
        check(&["Ä".as_bytes(), &raw, "Ю".as_bytes()].concat());
    }
    // What the results are, too: both of the last kind stay as they are, and so do letters around bytes that are no text.
    assert_eq!(fold_text("İK".as_bytes()), b"ik");
    assert_eq!(
        fold_text(&["Ä".as_bytes(), &[0xED, 0xA0, 0x80], "Ю".as_bytes()].concat()),
        ["ä".as_bytes(), &[0xED, 0xA0, 0x80], "ю".as_bytes()].concat()
    );
}

#[test]
fn a_lowercase_buffer_agrees_with_whole_names_for_every_letter_first_last_and_alone() {
    let mut buf = Vec::new();
    for name in ["ΟΔΟΣ", "ΟΔΟΣ.txt", "Σ", "ΑΣ ΒΣ", "ΑΣ", "İ", "ẞ", "Iİ.TXT"] {
        fold_into(name.as_bytes(), &mut buf);
        assert_eq!(buf, lower(name).as_bytes());
    }
    // Every two- and three-byte letter, between ASCII letters and at the end.
    for c in ('\u{80}'..='\u{FFFF}').step_by(1) {
        let (whole, one) = (format!("A{c}B{c}"), lower(&c.to_string()));
        fold_into(whole.as_bytes(), &mut buf);
        assert_eq!(buf, format!("a{one}b{one}").as_bytes());
    }
}
