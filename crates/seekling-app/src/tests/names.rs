use super::{Temp, strings};
use crate::files::{rename, unseen};
use crate::names::*;
use crate::settings::*;
use std::fs;

fn open(path: &str) -> Option<String> {
    openable(path, &[])
}

#[test]
fn names_and_paths() {
    let exts = [("a.TXT", "txt"), ("a", ""), (".gitignore", ""), ("a.b.gz", "gz")];
    assert!(exts.iter().all(|&(name, ext)| ext_of(name) == ext));
    assert_eq!(split_path(r"C:\a\b.txt"), (r"C:\a", "b.txt"));
    assert_eq!(split_path(r"C:\b.txt"), (r"C:\", "b.txt"));
    assert_eq!(split_path("C:"), ("", "C:"));
}

#[test]
fn only_full_paths_on_a_drive_are_opened() {
    assert_eq!(open(r"C:\a.txt").as_deref(), Some(r"C:\a.txt"));
    assert_eq!(open("C:").as_deref(), Some(r"C:\"));
    for bad in ["", "C", "cmd.exe", r"\\server\share\x.exe", "C:x.exe", r"1:\x", "https://x", r"\\?\C:\x", "é:", "€:\\x"] {
        assert_eq!(open(bad), None, "{bad}");
    }
}

#[test]
fn a_path_with_a_part_that_is_no_name_is_not_opened() {
    // Parts that lead elsewhere, or are empty.
    for bad in [r"C:\a\..\b", r"C:\..", r"C:\a\..", r"C:\.\x", r"C:\.", r"C:\a\.", r"C:\\server", r"C:\a\\b", r"C:\a\"] {
        assert_eq!(open(bad), None, "{bad}");
    }
    // Another separator, a stream, and control characters.
    for bad in [
        "C:/",
        "C:/a",
        r"C:\a/b",
        r"C:\a\..\/b",
        r"C:\a.txt:x.exe",
        r"C:\a:\b",
        r"C:\:x",
        "C:\\a\nb",
        "C:\\a\tb\\c",
        "C:\\x\\\u{1}",
        "C:\\\u{1f}",
    ] {
        assert_eq!(open(bad), None, "{bad}");
    }
}

#[test]
fn a_name_that_windows_would_shorten_is_not_opened() {
    // NTFS can hold these, but Windows drops the dots and spaces at the end: `x.exe.` would run `x.exe`.
    for bad in [
        r"C:\x.exe.",
        r"C:\x.exe ",
        r"C:\x.exe...",
        r"C:\x.exe. .",
        r"C:\a.\x.exe",
        r"C:\a \x.exe",
        r"C:\...",
        r"C:\...\x",
        r"C:\.. \x",
        r"C:\. ",
        r"C:\ ",
        r"C:\..a\b..",
        r"C:\файл.",
    ] {
        assert_eq!(open(bad), None, "{bad}");
    }
}

#[test]
fn other_names_that_ntfs_can_hold_are_still_opened() {
    for good in [
        r"C:\",
        r"C:\ a",
        r"C:\..a\..b",
        r"C:\a. b\c .txt",
        r"C:\a..b",
        r"C:\.gitignore",
        r"C:\Program Files (x86)\x y.exe",
        r"C:\Ünïcödé\файл 文.txt",
        r"c:\é",
        "C:\\a;b,c&d%e!f'g^h{i}[j]#k~l+m=n@o$p\u{7f}",
    ] {
        assert_eq!(open(good).as_deref(), Some(good));
    }
}

#[test]
fn a_path_that_ends_in_the_name_of_a_device_is_not_opened() {
    for bad in [r"C:\CON", r"C:\a\NUL", r"C:\Aux", r"C:\COM1", r"C:\lpt9", r"C:\com¹", r"C:\CONIN$", r"C:\a\conout$"] {
        assert_eq!(open(bad), None, "{bad}");
    }
    assert_eq!(openable(r"\\srv\s\a\nul", &strings(&[r"\\srv\s"])), None);
    for good in [
        r"C:\aux.c",
        r"C:\src\aux\b.txt",
        r"C:\com1.log",
        r"C:\prn.tar.gz",
        r"C:\console.txt",
        r"C:\com10.txt",
        r"C:\com",
        r"C:\nul1",
        r"C:\a.nul",
        r"C:\lpt10\a",
        r"C:\x con",
        r"C:\conin",
    ] {
        assert_eq!(open(good).as_deref(), Some(good));
    }
}

#[test]
fn a_path_on_a_server_is_opened_only_below_a_folder_that_was_added() {
    let mut s = Settings::default();
    assert!(add_folder(&mut s, r"\\Srv\pub\docs") && add_list(&mut s, r"\\nas\l\a.efu") && add_folder(&mut s, r"D:\x"));
    let ok = s.shares();
    assert_eq!(ok, [r"\\Srv\pub\docs", r"\\nas\l"]);
    for good in [r"\\srv\PUB\docs\a.txt", r"\\Srv\pub\docs", r"\\nas\l\b\c d.txt", r"C:\a"] {
        assert_eq!(openable(good, &ok).as_deref(), Some(good));
    }
    assert_eq!(renamed_path(r"\\srv\pub\a.txt", "b").as_deref(), Some(r"\\srv\pub\b"));
    assert_eq!(renamed_path(r"\\srv\pub", "b"), None);
    for bad in [
        r"\\srv\pub\docs2\a",
        r"\\srv\pub\docs2x",
        r"\\srv\pub",
        r"\\evil\x\a.exe",
        r"\\srv\pub\docs\..\a",
        r"\\srv\pub\docs\a.exe.",
        r"\\srv\pub\docs\",
        r"\\srv\pub\docs\a:b",
        r"\\?\C:\a",
        r"D:\x\..\y",
    ] {
        assert_eq!(openable(bad, &ok), None, "{bad}");
    }
}

#[test]
fn no_server_is_asked_because_a_file_list_names_it() {
    assert!(elsewhere(r"\\evil\x\a", r"C:\l.efu", 0) && elsewhere(r"\\nas\other\a", r"\\nas\l\a.efu", 0));
    assert!(!elsewhere(r"\\NAS\l\a", r"\\nas\l\a.efu", 0) && !elsewhere(r"C:\a", r"D:\l.efu", 0) && !elsewhere(r"\\srv\x\a", "", 0));
    // Z: stands for a server. A list on it may name what is beside it.
    let z = 1 << 25;
    assert!(elsewhere(r"Z:\a", r"C:\l.efu", z) && elsewhere(r"z:\a", r"\\nas\l\a.efu", z));
    assert!(!elsewhere(r"Z:\a", r"z:\l.efu", z) && !elsewhere(r"Z:\a", "", z) && !elsewhere(r"Y:\a", r"C:\l.efu", z));
}

#[test]
fn names_that_cannot_be_given_to_a_file() {
    let long = "a".repeat(256);
    for bad in [
        "", ".", "..", "a.", "a ", "a/b", r"a\b", "a:b", "a*", "?", "\"", "<", "a>", "|", "a\tb", "con", "CON.txt", "nul", "Com1",
        "lpt9.log", "com¹", "aux .x", "CONOUT$", &long,
    ] {
        assert!(bad_name(bad).is_some(), "{bad}");
    }
    let most = "é".repeat(255);
    for good in ["a", ".a", "a.b.c", "é", "файл.txt", "console", "com", "com10", "a  b", "nul1", "[x]", &most] {
        assert_eq!(bad_name(good), None, "{good}");
    }
}

#[test]
fn where_a_renamed_file_goes_and_what_of_its_name_is_selected() {
    assert_eq!(renamed_path(r"C:\a\b.txt", "c").as_deref(), Some(r"C:\a\c"));
    assert_eq!(renamed_path(r"C:\b.txt", "c").as_deref(), Some(r"C:\c"));
    for no in [r"C:\", "C:", "", r"\\server\x", "abcdef"] {
        assert_eq!(renamed_path(no, "c"), None, "{no}");
    }
    let stems = [("é.txt", false, 1), ("a.b.c", false, 3), (".git", false, 4), ("a.b", true, 3), ("😀.x", false, 2), ("", false, 0)];
    assert!(stems.iter().all(|&(name, dir, n)| stem_units(name, dir) == n));
}

#[test]
fn files_on_the_clipboard_and_folders_before_what_is_in_them() {
    let b = drop_files(&strings(&[r"C:\é", r"D:\x"]));
    // A header of 20 bytes, two paths of 4 letters with a zero each, and the last zero.
    assert_eq!((b.len(), b[0], b[16]), (20 + 10 + 10 + 2, 20, 1));
    assert_eq!((&b[26..32], &b[38..]), (&[0xE9, 0, 0, 0, b'D', 0][..], &[0; 4][..]));
    let all = strings(&[r"C:\a\x", r"C:\a b", r"C:\a", r"C:\a\y\z", r"C:\ab", r"C:\a"]);
    assert_eq!(outermost(&all), [r"C:\a", r"C:\a b", r"C:\ab"]);
    assert_eq!(outermost(&strings(&[r"C:\Foo\X", r"C:\foo"])), [r"C:\foo"]);
}

#[test]
fn what_starts_with_windows() {
    assert_eq!(start_line(r"C:\p q\s.exe", None), r#""C:\p q\s.exe" --hidden"#);
    assert_eq!(start_line(r"C:\s.exe", Some(r"D:\")), r#""C:\s.exe" --hidden --data "D:\\""#);
    assert_eq!(start_line(r"C:\s.exe", Some(r"D:\a")), r#""C:\s.exe" --hidden --data "D:\a""#);
}

#[test]
fn renaming_never_replaces_a_file() {
    let t = Temp::new();
    let at = |name: &str| format!("{}\\{name}", t.path());
    let text = |name: &str| fs::read_to_string(at(name)).unwrap();
    fs::write(at("a.txt"), "a").unwrap();
    fs::write(at("b.txt"), "b").unwrap();
    assert!(rename(&at("a.txt"), "b.txt", &[]).unwrap_err().contains("already"));
    assert_eq!((text("a.txt"), text("b.txt")), ("a".into(), "b".into()));
    assert!(rename(&at("a.txt"), r"..\c", &[]).is_err() && rename(r"C:\", "c", &[]).is_err());
    assert!(rename(&at("none"), "c", &[]).unwrap_err().contains("not there"));
    // Only the capitals change.
    assert_eq!(rename(&at("a.txt"), "A.txt", &[]), Ok(at("A.txt")));
    assert_eq!(rename(&at("A.txt"), "é.txt", &[]), Ok(at("é.txt")));
    assert_eq!(text("é.txt"), "a");
}

#[test]
fn a_data_folder_is_the_same_however_it_is_named() {
    let key = |path: &str| folder_key(&crate::app::full_path(path));
    let here = crate::app::full_path(".");
    assert_eq!(&here[1..2], ":");
    assert_eq!(key("data"), folder_key(&format!(r"{here}\data")));
    assert_eq!(key(r".\x\..\data\"), folder_key(&format!(r"{here}\Data")));
    assert_eq!(key(&format!("{here}/data")), key("data"));
    assert_eq!((folder_key(r"C:\A\Data\"), folder_key(r"C:\")), (r"c:\a\data".into(), "c:".into()));
    assert_ne!(folder_key(r"C:\data"), folder_key(r"C:\data2"));
}

#[test]
fn wildcards_are_no_names_and_odd_characters_are_shown_as_boxes() {
    for bad in [r"C:\a*", r"C:\?\b", "C:\\a\"b", r"C:\<a", r"C:\a>", r"C:\a|b"] {
        assert_eq!(open(bad), None, "{bad}");
    }
    // Such a name can be a real one, so it is opened.
    let turned = "C:\\a\u{202E}fdp.exe";
    assert_eq!(open(turned).as_deref(), Some(turned));
    assert_eq!(shown("a\u{202E}fdp.exe"), "a\u{FFFD}fdp.exe");
    assert_eq!(shown("a\tb\u{2028}c\u{2066}d\u{85}"), "a\u{FFFD}b\u{FFFD}c\u{FFFD}d\u{FFFD}");
    assert_eq!(shown("Größe 日本 😀 שלום.txt"), "Größe 日本 😀 שלום.txt");
}

#[test]
fn changes_are_told_for_folders_that_nobody_watches() {
    let slow = strings(&["F:", r"D:\Work", r"\\nas\pub"]);
    for path in [r"F:\a", r"D:\Work\x\y", r"\\nas\pub\x"] {
        assert!(unseen(path, &slow, &[]), "{path}");
        assert!(!unseen(path, &slow, &slow), "{path}");
    }
    for path in [r"D:\Workshop\a", r"D:\a", r"C:\a", r"D:\Work"] {
        assert!(!unseen(path, &slow, &[]), "{path}");
    }
}
