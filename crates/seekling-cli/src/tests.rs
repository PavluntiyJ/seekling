//! Whole commands, on files in a temporary folder of their own.

use crate::sf::run;
use seekling_engine::{Builder, F_DIR, Index, NONE, ROOT_REC, save};
use std::fs;
use std::path::PathBuf;

struct TempDir(PathBuf);

impl TempDir {
    fn new(name: &str) -> TempDir {
        let dir = std::env::temp_dir().join(format!("seekling-sf-{}-{name}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        TempDir(dir)
    }
    fn at(&self, name: &str) -> String {
        self.0.join(name).to_str().unwrap().into()
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// The exit code, the output and the errors.
fn sf(args: &[&str]) -> (u8, String, String) {
    let args: Vec<String> = args.iter().map(ToString::to_string).collect();
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let code = run(&args, &mut out, &mut err);
    (code, String::from_utf8(out).unwrap(), String::from_utf8(err).unwrap())
}

/// An index of a folder with these files.
fn index_of(label: &str, names: &[&str]) -> Index {
    let mut b = Builder::new();
    assert!(b.add(ROOT_REC, 5, ROOT_REC, F_DIR, 0, 0, label.as_bytes()));
    for (i, name) in names.iter().enumerate() {
        assert!(b.add(100 + i as u32, 1, ROOT_REC, 0, 7, 1_700_000_000, name.as_bytes()));
    }
    b.finish()
}

/// The lines without the last word of those that tell a time.
fn lines(out: &str) -> Vec<&str> {
    out.lines().map(|l| l.split(" in ").next().unwrap()).collect()
}

#[test]
fn help_is_an_answer_only_to_those_who_ask() {
    for args in [&[][..], &["help"]] {
        let (code, out, err) = sf(args);
        assert!(code == 0 && out.starts_with("sf: search file names\n\n  sf volumes  ") && err.is_empty());
    }
    for args in [&["foo"][..], &["index"], &["search", "x"], &["search", "--network", "x"], &["sync"], &["watch"], &["bench"]] {
        let (code, out, _) = sf(args);
        assert!(code == 2 && out.starts_with("sf: "), "{args:?}");
    }
}

#[test]
fn a_saved_index_is_searched() {
    let tmp = TempDir::new("search");
    let file = tmp.at("a.sfidx");
    fs::write(&file, save(&index_of("C:", &["one.txt", "two words.txt", "three.md"]))).unwrap();
    let (code, out, err) = sf(&["search", &file, "ext:txt"]);
    assert_eq!((code, lines(&out), &err[..]), (0, vec!["4 files loaded", r"C:\one.txt", r"C:\two words.txt", "2 matches"], ""));
    assert!(out.lines().last().unwrap().ends_with(" ms"));
    // Words after the file are one query.
    assert_eq!(lines(&sf(&["search", &file, "words", "two"]).1)[1..], [r"C:\two words.txt", "1 matches"]);
    let (code, _, err) = sf(&["search", &file, "runcount:>1"]);
    assert!(code == 2 && err.starts_with("runcount: works only in the window"));
    let (code, _, err) = sf(&["search", &file, "regex:("]);
    assert!(code == 2 && err.starts_with("bad query at 0: "), "{err}");
}

#[test]
fn no_more_than_fifty_paths_are_shown() {
    let tmp = TempDir::new("fifty");
    let file = tmp.at("a.sfidx");
    let names: Vec<String> = (0..70).map(|i| format!("{i}.txt")).collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    fs::write(&file, save(&index_of("C:", &names))).unwrap();
    let out = sf(&["search", &file, "ext:txt"]).1;
    assert!(out.lines().count() == 52 && lines(&out)[51] == "70 matches");
    let out = sf(&["search", &file, "ext:txt count:3"]).1;
    assert!(out.lines().count() == 5 && lines(&out)[4] == "3 matches");
}

#[test]
fn servers_named_in_an_index_are_not_asked() {
    let tmp = TempDir::new("servers");
    let file = tmp.at("a.sfidx");
    fs::write(&file, save(&index_of(r"\\server.invalid\share", &["one.txt", "two.txt"]))).unwrap();
    let (code, out, err) = sf(&["search", &file, "content:x", "ext:txt"]);
    assert!(code == 0 && lines(&out)[1] == "0 matches");
    assert!(err.starts_with("2 files were left out") && err.contains("--network asks"));
    // Real files of this folder are read.
    fs::write(tmp.at("one.txt"), "needle").unwrap();
    fs::write(tmp.at("two.txt"), "hay").unwrap();
    fs::write(&file, save(&index_of(tmp.0.to_str().unwrap(), &["one.txt", "two.txt"]))).unwrap();
    let (_, out, err) = sf(&["search", &file, "content:needle"]);
    assert!(lines(&out)[1..] == [&tmp.at("one.txt"), "1 matches"] && err.is_empty(), "{out}{err}");
}

#[test]
fn too_many_files_are_not_read() {
    let tmp = TempDir::new("many");
    let file = tmp.at("a.sfidx");
    let names: Vec<String> = (0..=seekling_native::MAX_READ).map(|i| i.to_string()).collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    fs::write(&file, save(&index_of(r"C:\none of these exist", &names))).unwrap();
    let (code, _, err) = sf(&["search", &file, "file:", "content:x"]);
    assert!(code == 2 && err.starts_with("content: would read 100001 files"), "{err}");
}

#[test]
fn files_that_are_no_index_are_refused() {
    let tmp = TempDir::new("bad");
    let none = tmp.at("none");
    assert_eq!(sf(&["search", &none, "x"]), (1, String::new(), format!("{none}: No such file or directory\n")));
    fs::write(tmp.at("junk"), "junk").unwrap();
    let junk = tmp.at("junk");
    for args in [&["search", &junk, "1"][..], &["sync", &junk], &["watch", &junk], &["watch", &junk, "1"]] {
        assert_eq!(sf(args), (1, String::new(), "bad index file: the file is too short\n".into()));
    }
}

#[test]
fn what_is_asked_for_in_a_wrong_way_is_not_guessed() {
    for args in [
        &["sync", "a", "b"][..],
        &["watch", "a", "soon"],
        &["watch", "a", "1", "2"],
        &["bench", "many"],
        &["bench"],
        &["volumes", "C:"],
        &["index", "C:", "a", "b"],
    ] {
        let (code, out, _) = sf(args);
        assert!(code == 2 && out.starts_with("sf: search file names"), "{args:?}");
    }
}

#[test]
fn an_index_without_a_journal_is_not_brought_up_to_date() {
    let tmp = TempDir::new("sync");
    let file = tmp.at("a.sfidx");
    let sync = |ix: &Index| {
        fs::write(&file, save(ix)).unwrap();
        let (code, out, _) = sf(&["sync", &file]);
        (code, out.lines().last().unwrap().to_string())
    };
    let empty = Builder::new().finish();
    assert_eq!(empty.root(), NONE);
    assert_eq!(sync(&empty), (1, "this index is empty: index the volume again".into()));
    assert_eq!(sync(&index_of(r"UNC\server.invalid\share", &[])), (1, "this volume has no change journal".into()));
    // The journal of the system drive is another one by now.
    let mut ix = index_of(&std::env::var("SystemDrive").unwrap(), &["x"]);
    (ix.journal, ix.next_usn) = (1, 1);
    let was = save(&ix);
    assert_eq!(sync(&ix), (3, "the journal no longer covers this index: index the volume again".into()));
    assert_eq!(fs::read(&file).unwrap(), was);
}

#[test]
fn a_file_is_replaced_whole_or_not_at_all() {
    let tmp = TempDir::new("whole");
    let file = tmp.at("a");
    for text in ["first", "second and longer", ""] {
        assert!(crate::sf::write_whole(&file, text.as_bytes()).is_ok());
        assert_eq!(fs::read_to_string(&file).unwrap(), text);
    }
    fs::create_dir(tmp.at("folder")).unwrap();
    assert!(crate::sf::write_whole(&tmp.at("folder"), b"x").is_err());
    assert!(crate::sf::write_whole(&tmp.at(r"none\a"), b"x").is_err());
    // Nothing half done stays behind.
    assert_eq!(fs::read_dir(&tmp.0).unwrap().count(), 2);
}

#[test]
fn volumes_and_benchmarks_are_printed_as_scripts_read_them() {
    let (code, out, _) = sf(&["volumes"]);
    let system = std::env::var("SystemDrive").unwrap();
    assert!(code == 0 && out.lines().any(|l| l.starts_with(&format!("{system} ")) && l.contains(" serial=")));
    assert_eq!(sf(&["index", "1:"]), (1, "1: is not a local volume\n".into(), String::new()));
    let (code, out, _) = sf(&["bench", "2000"]);
    let names: Vec<&str> = out.lines().map(|l| l.split(' ').next().unwrap()).collect();
    assert!(code == 0 && ["build", "working_set", "private"].iter().all(|n| names.contains(n)), "{out}");
    assert!(out.lines().all(|l| matches!(l.split(' ').nth(2), Some("ms" | "KB"))), "{out}");
}
