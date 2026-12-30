use super::*;
use crate::filelist::read_capped;

/// Every path in a list, sorted, with a mark for folders.
fn listed(text: &str, base: &str) -> Vec<String> {
    let Some(all) = read_efu(text.as_bytes(), base) else { return vec!["refused".into()] };
    let mut out = Vec::new();
    for (_, ix) in &all {
        for i in (0..ix.len()).filter(|&i| ix.parent[i] != NONE) {
            out.push(format!("{}{} {} {}", ix.path(i), if ix.is_dir(i) { r"\" } else { "" }, ix.size[i], ix.mtime[i]));
        }
    }
    out.sort();
    out
}

#[test]
fn a_list_that_was_saved_reads_back() {
    assert!(is_efu(br"C:\a\B.EFU") && !is_efu(b"list.csv") && !is_efu(b"efu"));
    let text = [
        EFU_HEADER,
        &efu_line("C:\\Docs\\Отчёт, \"b\".txt", false, 1234, 1_766_750_400, 0x20),
        &efu_line(r"C:\Docs", true, 0, 1_766_750_401, 0x12),
    ]
    .concat();
    assert_eq!(listed(&text, "D:"), ["C:\\Docs\\ 0 1766750401", "C:\\Docs\\Отчёт, \"b\".txt 1234 1766750400"]);
    // What the row of the folder says counts although a file in it came first.
    let ix = &read_efu(text.as_bytes(), "D:").unwrap()[0].1;
    let dirs: Vec<usize> = (0..ix.len()).filter(|&i| ix.is_dir(i) && ix.parent[i] != NONE).collect();
    assert!(dirs.len() == 1 && ix.flags[dirs[0]] & F_HIDDEN != 0);
}

#[test]
fn a_list_can_have_its_columns_in_any_order_or_only_the_names() {
    let mixed = "Attributes,Filename,Date Created,Date Modified,Size\n16,D:\\Folder,,,\n0x20,D:\\a.txt,,2025-03-04T05:06:07,7\n";
    assert_eq!(listed(mixed, ""), [r"D:\Folder\ 0 0", r"D:\a.txt 7 1741064767"]);
    assert_eq!(listed("\u{FEFF}Filename\nC:\\a\\\nc:/a/b.txt\n\n", ""), [r"C:\a\ 0 0", r"C:\a\b.txt 0 0"]);
    for bad in ["Size,Attributes\n1,2\n", "", &format!("{EFU_HEADER}\"C:\\open")] {
        assert_eq!(listed(bad, ""), ["refused"]);
    }
    // Numbers that are none, or too large.
    let odd = "Filename,Size,Date Modified,Attributes\nC:\\a,99999999999999999999,2025-02-31,99999999999\n";
    assert_eq!(listed(odd, ""), [r"C:\a 0 0"]);
}

#[test]
fn paths_in_a_list_start_at_a_drive_a_share_or_the_folder_of_the_list() {
    let text = r"Filename
sub\x.txt
..\up.txt
..\..\..\..\top.txt
\\server\share\dir\y.txt
\\server
https://example.com/z
1:\no
";
    let want = [
        r"E:\lists\ 0 0",
        r"E:\lists\all\ 0 0",
        r"E:\lists\all\sub\ 0 0",
        r"E:\lists\all\sub\x.txt 0 0",
        r"E:\lists\up.txt 0 0",
        r"E:\top.txt 0 0",
        r"\\server\share\dir\ 0 0",
        r"\\server\share\dir\y.txt 0 0",
    ];
    assert_eq!(listed(text, r"E:\lists\all"), want);
    assert!(listed(&format!("Filename\nC:\\{}b\n", r"a\".repeat(5000)), "").is_empty());
}

#[test]
fn a_long_list_takes_time_in_step_with_its_length() {
    let mut text = String::from("Filename\n");
    for i in 0..60_000 {
        text += &format!("C:\\d{}\\f{i}\n", i / 100);
    }
    let start = std::time::Instant::now();
    let all = read_efu(text.as_bytes(), "").unwrap();
    assert!(all.len() == 1 && all[0].1.len() == 60_601);
    assert!(start.elapsed().as_secs() < 20);
}

#[test]
fn damage_in_a_list_is_survived() {
    let good = [EFU_HEADER, &efu_line(r"C:\a\b.txt", false, 12, 1_766_750_400, 0x20), "\\\\s\\t\\u,1,2025-01-01T00:00:00,,0x20\n"].concat();
    for i in 0..good.len() {
        for v in *b"\0\xFF\",\\\n" {
            let mut b = good.clone().into_bytes();
            b[i] = v;
            read_efu(&b, "C:");
        }
    }
}

#[test]
fn a_list_makes_indexes_for_no_more_than_256_drives_and_shares() {
    let text: String = (0..300).map(|i| format!("\\\\s\\t{i}\\f\n")).collect();
    assert_eq!(read_efu(format!("Filename\n{text}").as_bytes(), "").unwrap().len(), 256);
}

#[test]
fn a_list_with_more_than_64_columns_is_refused() {
    // The name is the first of them.
    assert_eq!(listed(&format!("Filename{}\nC:\\a\n", ",x".repeat(63)), ""), [r"C:\a 0 0"]);
    assert_eq!(listed(&format!("Filename{}\nC:\\a\n", ",x".repeat(64)), ""), ["refused"]);
    assert_eq!(listed(&format!("Filename\nC:\\a{}\n", ",x".repeat(64)), ""), ["refused"]);
}

#[test]
fn a_list_over_the_size_limit_is_refused() {
    let data = b"Filename\nC:\\a\n";
    assert_eq!(EFU_MAX_FILE, 536_870_912);
    assert!(read_capped(data, "", data.len(), 9).is_some());
    assert!(read_capped(data, "", data.len() - 1, 9).is_none());
}

#[test]
fn a_list_with_too_many_rows_is_refused_whatever_they_say() {
    let rows = |text: &str, most| read_capped(format!("Filename\n{text}").as_bytes(), "C:", 1000, most).is_some();
    // Lines count, also those that make no row, and so do folders that are only on the way. A drive is a row too.
    assert!(rows("a\nb\n", 2) && !rows("a\nb\nc\n", 2));
    assert!(rows("\n\n\n", 3) && !rows("\n\n\n\n", 3));
    assert!(rows(r"C:\a\b\c\d", 4) && !rows(r"C:\a\b\c\d", 3));
}

/// Whole lists, for `write_questions`.
pub(super) fn samples() -> Vec<Vec<u8>> {
    let saved = [
        EFU_HEADER,
        &efu_line("C:\\Docs\\Отчёт, \"b\".txt", false, 1234, 1_766_750_400, 0x20),
        &efu_line(r"C:\Docs", true, 0, 1_766_750_401, 0x12),
        "\\\\s\\t\\u,1,2025-01-01T00:00:00,,0x20\n",
    ];
    vec![
        saved.concat().into(),
        "Attributes,Filename,Date Created,Date Modified,Size\n16,D:\\Folder,,,\n0x20,D:\\a.txt,,2025-03-04T05:06:07,7\n".into(),
        "\u{FEFF}Filename\nC:\\a\\\nc:/a/b.txt\nsub\\x.txt\n..\\up.txt\n..\\..\\..\\top.txt\n\\\\server\nhttps://example.com/z\n1:\\no\n".into(),
        "Filename,Size,Date Modified,Attributes\nC:\\a,99999999999999999999,2025-02-31,99999999999\nC:\\A,133000000000000000,133000000000000000,1\n".into(),
    ]
}
