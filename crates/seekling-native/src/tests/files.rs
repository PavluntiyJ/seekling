//! Scans and the change journal.

use super::*;
use crate::journal::*;
use seekling_engine::ntfs::{R_DELETE, Usn};
use seekling_engine::{Builder, Change, F_DIR, Index, NONE, ROOT_REC};
use std::fs::File;
use windows_sys::Win32::Storage::FileSystem::FILE_READ_ATTRIBUTES;

fn record_of(path: &str) -> u32 {
    let h = open(path.as_bytes(), FILE_READ_ATTRIBUTES, SHARE_ALL, BACKUP).unwrap();
    Basic::of(&h).unwrap().id().1 as u32
}

/// An index of one folder that a volume's journal can keep up to date: the folder keeps its real record number, under a stand-in
/// for the volume root.
fn watch_folder(path: &str, h: &File) -> Index {
    let rec = record_of(path);
    let j = journal(h).unwrap();
    let (mut rows, denied) = scan(path, "T:", true, &GO);
    assert_eq!(denied, 0);
    for up in &mut rows.parent[1..] {
        if *up == ROOT_REC {
            *up = rec;
        }
    }
    assert!(rows.add(rec, 0, ROOT_REC, F_DIR, 0, 0, b"top"));
    let mut ix = rows.finish();
    ix.journal = j.id;
    ix.next_usn = j.next;
    ix
}

/// Every path under the folder, sorted, with a mark on folders.
fn listing(ix: &Index) -> Vec<String> {
    let live = (0..ix.len()).filter(|&i| !ix.is_dead(i) && ix.rooted(i));
    let mut out: Vec<String> = live.map(|i| ix.path(i) + if ix.is_dir(i) { "\\" } else { "" }).collect();
    out.retain(|p| p.starts_with(r"T:\top\") && p != r"T:\top\");
    out.sort();
    out
}

#[test]
fn the_journal_keeps_an_index_equal_to_a_fresh_scan() {
    seeds(|seed| {
        let tmp = TempDir::new();
        let top = tmp.path();
        let h = open_journal(label(top)).unwrap();
        let mut r = Rng(seed);
        let mut ix = watch_folder(top, &h);
        let (mut dirs, mut files) = (vec![top.to_string()], vec![]);
        for step in 0..60 {
            stir(&mut r, step, &mut dirs, &mut files);
            if step % 9 == 8 {
                assert!(catch_up(&mut ix, &h));
            }
        }
        settle(&mut ix, &h, top);
        // The same must hold after a save, and for an index that was closed while files changed.
        let mut again = engine::load(&engine::save(&ix)).unwrap();
        let new = format!(r"{top}\while closed.bin");
        fs::write(&new, [7; 1234]).unwrap();
        settle(&mut again, &h, top);
        let rows = again.rows_of(record_of(&new));
        assert!(rows.len() == 1 && again.size[rows[0] as usize] == 1234);
    });
}

#[test]
fn new_files_that_take_over_the_record_numbers_of_deleted_ones() {
    let tmp = TempDir::new();
    let top = tmp.path();
    let h = open_journal(label(top)).unwrap();
    for i in 0..150 {
        fs::write(format!(r"{top}\old{i}.txt"), "x").unwrap();
    }
    let mut ix = watch_folder(top, &h);
    for round in 0..3 {
        // All in one batch, so that the index sees old and new owners of a number together.
        for i in 0..150 {
            let old = if round == 0 { format!(r"{top}\old{i}.txt") } else { format!(r"{top}\a{}\b\new{i}.txt", round - 1) };
            fs::remove_file(old).unwrap();
        }
        let dir = format!(r"{top}\a{round}\b");
        fs::create_dir_all(&dir).unwrap();
        for i in 0..150 {
            fs::write(format!(r"{dir}\new{i}.txt"), "y").unwrap();
        }
        settle(&mut ix, &h, top);
        let moved = format!(r"{top}\moved{round}");
        rename(&dir, &moved);
        rename(&moved, &dir);
    }
    settle(&mut ix, &h, top);
}

/// Checks that the index becomes what is on the disk. The journal has a deletion only once every program has closed the file, and
/// a virus scanner may still be reading it, so this can take a moment.
fn settle(ix: &mut Index, h: &File, top: &str) {
    let same = soon(|| {
        assert!(catch_up(ix, h));
        listing(ix) == listing(&watch_folder(top, h))
    });
    if !same {
        assert_eq!(listing(ix), listing(&watch_folder(top, h)));
    }
}

fn system_drive() -> String {
    label(&std::env::var("SystemRoot").unwrap_or(r"C:\Windows".into())).to_string()
}

#[test]
fn a_deleted_file_goes_even_when_its_record_belongs_to_a_closed_one_now() {
    let drive = system_drive();
    let h = open_journal(&drive).unwrap();
    // A folder on every Windows drive that only the system may open.
    let ix = list_of(&format!("{drive}\\"), true, true).rows.finish();
    let i = (0..ix.len()).find(|&i| ix.name(i) == b"System Volume Information").unwrap();
    let (rec, seq) = (ix.rec[i], ix.seq[i]);
    let recs = [Usn { rec, seq: seq - 1, parent: 5, reason: R_DELETE }, Usn { rec, seq, parent: 5, reason: 0x100 }];
    assert!(matches!(look(&h, &recs, &GO)[..], [Change::Taken { .. }]));
}

#[test]
fn a_lookup_that_is_told_to_stop_does() {
    let tmp = TempDir::new();
    let h = open(tmp.path().as_bytes(), FILE_READ_ATTRIBUTES, SHARE_ALL, BACKUP).unwrap();
    let recs = [Usn { rec: 100, seq: 1, parent: 5, reason: R_DELETE }];
    assert_eq!(look(&h, &recs, &GO).len(), 1);
    assert_eq!(look(&h, &recs, &AtomicBool::new(true)).len(), 0);
}

#[test]
fn a_journal_that_was_reset_or_has_moved_on_asks_for_a_rebuild() {
    let j = Journal { id: 7, first: 100, next: 900 };
    assert!(continues(j, 7, 100) && continues(j, 7, 900));
    assert!(!continues(j, 8, 500) && !continues(j, 7, 99) && !continues(j, 7, 901));
    let tmp = TempDir::new();
    let mut ix = Index::new();
    ix.journal = 12345;
    ix.next_usn = 1;
    assert!(!catch_up(&mut ix, &open_journal(label(tmp.path())).unwrap()));
    // A drive that is gone, and a handle that has no journal.
    assert!(open_journal("1:").is_none());
    let folder = open(tmp.path().as_bytes(), FILE_READ_ATTRIBUTES, SHARE_ALL, BACKUP).unwrap();
    assert!(!catch_up(&mut ix, &folder));
}

#[test]
fn long_paths_junctions_and_folders_without_a_journal() {
    let tmp = TempDir::new();
    let top = tmp.path();
    let deep = (0..12).fold(top.to_string(), |p, i| p + &format!(r"\a folder with quite a long name number {i}"));
    assert!(deep.len() > 400);
    // \\?\ lets the test itself make a path this long.
    fs::create_dir_all(format!(r"\\?\{deep}")).unwrap();
    fs::write(format!(r"\\?\{deep}\bottom.txt"), "x").unwrap();
    let junction = format!(r"{top}\loop");
    cmd(&["/c", "mklink", "/J", &junction, top]);
    for real in [true, false] {
        let (rows, denied) = scan(top, "T:", real, &GO);
        let ix = rows.finish();
        assert_eq!(denied, 0);
        // Twelve folders, the file, the junction and the root. The junction is not entered.
        assert_eq!(ix.len(), 15);
        assert!((0..15).all(|i| ix.rooted(i)));
        assert_eq!((0..15).filter(|&i| ix.path(i).ends_with(r"number 11\bottom.txt")).count(), 1);
    }
    assert_eq!(scan(top, "T:", false, &AtomicBool::new(true)).0.len(), 1);
    let (none, denied) = scan(&format!(r"{top}\not here"), "T:", false, &GO);
    assert!(denied == 1 && none.len() == 1);
    cmd(&["/c", "rmdir", &junction]);
}

/// A listing with a folder `sub` that has `flags`, and a file.
fn made_up(id: Option<Id>, flags: u8) -> Found {
    let mut rows = Builder::new();
    assert!(rows.add(100, 0, ROOT_REC, F_DIR | flags, 0, 0, b"sub"));
    assert!(rows.add(101, 0, ROOT_REC, 0, 0, 0, b"file"));
    Found { rows, dirs: vec![0], denied: false, id }
}

fn top_of(path: &str) -> Dir {
    Dir { path: path.into(), rec: ROOT_REC, follow: true }
}

#[test]
fn a_folder_under_two_names_is_listed_once() {
    let (mut w, mut below) = (Walk::new("T:"), vec![]);
    let dir = top_of(r"T:\");
    for _ in 0..2 {
        assert!(w.gather(&dir, made_up(Some((1, 2)), 0), false, &mut below));
    }
    assert!(w.all.len() == 3 && below.len() == 1);
    // Another folder, and two that can't say which they are.
    for id in [Some((1, 4)), None, None] {
        assert!(w.gather(&dir, made_up(id, 0), false, &mut below));
    }
    assert!(w.all.len() == 9 && below.len() == 4);
}

#[test]
fn a_reparse_folder_that_is_no_link_is_opened_as_what_it_stands_for() {
    let (mut w, mut below) = (Walk::new("T:"), vec![]);
    for flags in [engine::F_REPARSE, 0] {
        assert!(w.gather(&top_of(r"T:\"), made_up(None, flags), false, &mut below));
    }
    assert_eq!(below.iter().map(|d| d.follow).collect::<Vec<_>>(), [true, false]);
}

#[test]
fn the_layers_of_windows_containers_are_listed_but_not_entered() {
    assert!(is_layers(br"C:\ProgramData\Microsoft\Windows\Containers\Layers"));
    assert!(is_layers(br"d:\programdata\MICROSOFT\windows\containers\layers"));
    assert!(!is_layers(br"C:\ProgramData\Microsoft\Windows\Containers\Layer5"));
    assert!(!is_layers(br"C:\ProgramData\Microsoft\Windows\Containers"));
    assert!(!is_layers(br"C:\x\ProgramData\Microsoft\Windows\Containers\Layers"));
    assert!(!is_layers(b""));
    // Also when it is written in another way, and all that is in it.
    for p in [
        r"\\?\C:\ProgramData\Microsoft\Windows\Containers\Layers",
        "C:/ProgramData/Microsoft/Windows/Containers/Layers/",
        r"C:\ProgramData\Microsoft\Windows\Containers\Layers\a\b",
    ] {
        assert!(is_layers(p.as_bytes()), "{p}");
        // Nothing is opened: only the row for the folder itself is made.
        let (rows, denied) = scan(p, "x", false, &AtomicBool::new(false));
        assert!(rows.len() == 1 && denied == 1);
    }
    assert!(!is_layers(br"C:\ProgramData\Microsoft\Windows\Containers\Layers2\a"));
    for real in [true, false] {
        let (mut w, mut below) = (Walk::new("C:"), vec![]);
        let mut f = Found { dirs: vec![0, 1], ..Found::default() };
        assert!(f.rows.add(100, 0, ROOT_REC, F_DIR, 0, 0, b"Layers"));
        assert!(f.rows.add(101, 0, ROOT_REC, F_DIR, 0, 0, b"Other"));
        assert!(w.gather(&top_of(r"C:\ProgramData\Microsoft\Windows\Containers"), f, real, &mut below));
        assert!(w.all.len() == 3 && below.len() == 1);
        assert_eq!(below[0].path, br"C:\ProgramData\Microsoft\Windows\Containers\Other");
    }
}

#[test]
fn a_folder_with_a_record_number_that_was_entered_is_left_out() {
    let (mut w, mut below) = (Walk::new("T:"), vec![]);
    for _ in 0..2 {
        assert!(w.gather(&top_of(r"T:\"), made_up(None, 0), true, &mut below));
    }
    // The file is there twice, as a file with two links would be.
    assert!(below.len() == 1 && w.all.rec == [ROOT_REC, 100, 101, 101] && !w.all.rec.contains(&NONE));
}

#[test]
fn a_scan_stops_when_the_index_is_full() {
    let (mut w, mut below) = (Walk::new("T:"), vec![]);
    w.next_rec = 0xFFFF_FFEF;
    assert!(!w.gather(&top_of(r"T:\"), made_up(None, 0), false, &mut below));
    assert!(w.all.len() == 1 && below.is_empty());
}

#[test]
fn a_folder_that_became_a_junction_is_not_followed_but_the_root_of_a_scan_is() {
    let tmp = TempDir::new();
    let at = |name: &str| format!(r"{}\{name}", tmp.path());
    fs::create_dir_all(at(r"target\sub")).unwrap();
    fs::write(at(r"target\file.txt"), "x").unwrap();
    cmd(&["/c", "mklink", "/J", &at("to"), &at("target")]);
    assert_eq!(list_of(&at("to"), false, true).rows.len(), 0);
    assert_eq!(list_of(&at("to"), true, true).rows.len(), 2);
    assert_eq!(list_of(&at("target"), false, true).rows.len(), 2);
    // A junction inside the folder leads out of it, and nothing there is listed.
    fs::create_dir(at("from")).unwrap();
    cmd(&["/c", "mklink", "/J", &at(r"from\out"), &at("target")]);
    for real in [true, false] {
        for (name, len) in [("to", 3), ("from", 2)] {
            let (rows, denied) = scan(&at(name), "T:", real, &GO);
            assert!(denied == 0 && rows.len() == len);
        }
    }
    cmd(&["/c", "rmdir", &at(r"from\out")]);
    // Two ways to one folder give one id, which only scans without record numbers ask for.
    let id = list_of(&at("target"), true, false).id;
    assert_eq!(list_of(&at("to"), true, false).id, id);
    assert_ne!(list_of(&at(r"target\sub"), true, false).id, id);
    assert_eq!(list_of(&at("target"), true, true).id, None);
    // FileIdInfo agrees with the older call, so it is read at the right places.
    let (serial, low) = Basic::of(&open(at("target").as_bytes(), FILE_READ_ATTRIBUTES, SHARE_ALL, BACKUP).unwrap()).unwrap().id();
    let (volume, number) = id.unwrap();
    assert!(volume as u32 == serial && number == low.into());
    cmd(&["/c", "rmdir", &at("to")]);
}

#[test]
fn a_scan_ends_where_the_deepest_path_does() {
    let tmp = TempDir::new();
    let top = tmp.path();
    // The root is at depth 1, so the 511th folder is at the limit of 512.
    let last = format!(r"\\?\{top}{}", r"\a".repeat(510));
    fs::create_dir_all(format!(r"{last}\a\a\a\a\a")).unwrap();
    fs::write(format!(r"{last}\kept"), "x").unwrap();
    fs::write(format!(r"{last}\a\cut"), "x").unwrap();
    for real in [true, false] {
        let (rows, denied) = scan(top, "T:", real, &GO);
        // The label, 511 folders and one file, and nothing that would be dropped later.
        assert!(denied == 0 && rows.len() == 513);
        assert_eq!(rows.finish().live(), 513);
    }
}

#[test]
fn a_level_wider_than_a_slice_is_listed_whole() {
    let tmp = TempDir::new();
    let top = tmp.path();
    let n = SLICE + 4;
    for i in 0..n {
        fs::create_dir(format!(r"{top}\{}", 10_000 + i)).unwrap();
    }
    // One below the first slice and one below the second, where the path comes from another place.
    let ends = [0, n - 1].map(|i| format!(r"{}\in", 10_000 + i));
    for dir in &ends {
        fs::create_dir(format!(r"{top}\{dir}")).unwrap();
        fs::write(format!(r"{top}\{dir}\file"), "x").unwrap();
    }
    let (rows, denied) = scan(top, "T:", true, &GO);
    assert!(denied == 0 && rows.len() == 1 + n + 4);
    let ix = rows.finish();
    let paths: Vec<String> = (0..ix.len()).map(|i| ix.path(i)).collect();
    assert!(ends.iter().all(|dir| paths.contains(&format!(r"T:\{dir}\file"))));
}
