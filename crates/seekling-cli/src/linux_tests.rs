//! Whole commands, on files in a temporary folder of their own.

use crate::linux::run;
use std::ffi::OsString;
use std::os::unix::ffi::OsStringExt;
use std::path::PathBuf;
use std::{env, fs, process};

struct TempDir(PathBuf);

impl TempDir {
    fn new(name: &str) -> TempDir {
        let dir = fs::canonicalize(env::temp_dir()).unwrap().join(format!("seekling-sf-{}-{name}", process::id()));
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
fn sf_raw(args: &[OsString]) -> (u8, String, String) {
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let code = run(args, &mut out, &mut err);
    (code, String::from_utf8_lossy(&out).into_owned(), String::from_utf8(err).unwrap())
}
fn sf(args: &[&str]) -> (u8, String, String) {
    sf_raw(&args.iter().map(OsString::from).collect::<Vec<_>>())
}

/// The lines without what tells a time.
fn lines(out: &str) -> Vec<&str> {
    out.lines().map(|l| l.split(" in ").next().unwrap()).collect()
}

#[test]
fn help_is_an_answer_only_to_those_who_ask() {
    for args in [&[][..], &["help"]] {
        let (code, out, err) = sf(args);
        assert!(code == 0 && out.starts_with("sf: search file names\n\n  sf volumes  ") && err.is_empty());
    }
    for args in [&["foo"][..], &["volumes", "x"], &["index"], &["index", "a", "b", "c"], &["search", "x"], &["bench"]] {
        let (code, out, _) = sf(args);
        assert!(code == 2 && out.starts_with("sf: "), "{args:?}");
    }
    assert_eq!(sf_raw(&[OsString::from_vec(vec![0xFF])]).0, 2);
}

#[test]
fn a_folder_is_indexed_and_searched() {
    let tmp = TempDir::new("search");
    fs::create_dir(tmp.at("tree")).unwrap();
    for i in 0..60 {
        fs::write(tmp.at(&format!("tree/{i}.txt")), "").unwrap();
    }
    fs::write(tmp.at("tree/two words.md"), "needle").unwrap();
    let file = tmp.at("a.sfidx");
    let (code, out, err) = sf(&["index", &tmp.at("tree"), &file]);
    assert!(code == 0 && out.contains("; 0 folders refused\nsaved ") && err.is_empty(), "{out}{err}");
    // Words after the file are one query.
    let (code, out, _) = sf(&["search", &file, "words", "two"]);
    assert_eq!((code, &lines(&out)[1..]), (0, &[&tmp.at("tree/two words.md")[..], "1 matches"][..]));
    assert_eq!(lines(&sf(&["search", &file, "content:needle"]).1)[2], "1 matches");
    let out = sf(&["search", &file, "ext:txt"]).1;
    assert!(out.lines().count() == 52 && lines(&out)[51] == "60 matches");
    let (code, _, err) = sf(&["search", &file, "runcount:>1"]);
    assert!(code == 2 && err.starts_with("runcount: works only in the window"));
    let (code, _, err) = sf(&["search", &file, "regex:("]);
    assert!(code == 2 && err.starts_with("bad query at 0: "), "{err}");
}

#[test]
fn what_is_no_index_or_no_folder_is_refused() {
    let tmp = TempDir::new("bad");
    let none = tmp.at("none");
    for args in [&["search", &none, "x"][..], &["index", &none, &none]] {
        let (code, _, err) = sf(args);
        assert!(code == 1 && err.starts_with(&format!("{none}: No such file or directory")), "{err}");
    }
    fs::write(tmp.at("junk"), "junk").unwrap();
    assert_eq!(sf(&["search", &tmp.at("junk"), "x"]), (1, String::new(), "bad index file: the file is too short\n".into()));
}

#[test]
fn mounts_and_benchmarks_are_printed() {
    let (code, out, _) = sf(&["volumes"]);
    assert!(code == 0 && out.lines().any(|l| l.starts_with("/ ")) && out.lines().any(|l| l.starts_with("/proc proc left out")), "{out}");
    let (code, out, _) = sf(&["bench", "2000"]);
    let names: Vec<&str> = out.lines().map(|l| l.split(' ').next().unwrap()).collect();
    assert!(code == 0 && ["build", "rss"].iter().all(|n| names.contains(n)), "{out}");
    assert!(out.lines().all(|l| matches!(l.split(' ').nth(2), Some("ms" | "KB"))), "{out}");
}
