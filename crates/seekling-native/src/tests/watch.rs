//! Watching folders that have no change journal.

use super::*;
use seekling_engine::{Fact, Index, trace};
use std::os::windows::prelude::*;
use windows_sys::Win32::Storage::FileSystem::FILE_READ_ATTRIBUTES;

/// Brings an index up to date as the program does for a drive without a journal.
fn follow(ix: &mut Index, e: &mut Eye, top: &str) {
    let seen = e.look();
    assert!(!seen.missed && !seen.over);
    let t = trace(&seen.events);
    ix.move_folders(&t.moves);
    let (_, fresh) = ix.settle_paths(&t.touched, &facts(top, &t.touched, &GO));
    for p in fresh {
        ix.graft(&p, &scan(&format!(r"{top}\{p}"), "T:", false, &GO).0);
    }
}

/// How many names a file has. When one with several is written to under one name, a folder goes on showing the old size under
/// the others. If another program had it open by its number just then, as the tests of the journal do with every file that
/// changes, NTFS puts that right later and reports nothing. So nobody who watches can know of it.
fn links(path: &str) -> u32 {
    Basic::of(&open(path.as_bytes(), FILE_READ_ATTRIBUTES, SHARE_ALL, BACKUP).unwrap()).unwrap().links()
}

/// Every path with its size.
fn sized(ix: &Index) -> Vec<(String, bool, u64)> {
    let mut out: Vec<_> = (0..ix.len()).filter(|&i| !ix.is_dead(i)).map(|i| (ix.path(i), ix.is_dir(i), ix.size[i])).collect();
    out.sort();
    out
}

#[test]
fn watching_a_folder_keeps_an_index_equal_to_a_fresh_scan() {
    seeds(|seed| {
        let tmp = TempDir::new();
        let top = tmp.path();
        let (before, deep) = (format!(r"{top}\before"), format!(r"{top}\before\deep"));
        fs::create_dir_all(&deep).unwrap();
        fs::write(format!(r"{deep}\x.txt"), "12345").unwrap();
        let mut e = watch(top).unwrap();
        let fresh = || scan(top, "T:", false, &GO).0.finish();
        let mut ix = fresh();
        let mut r = Rng(seed);
        let (mut dirs, mut files) = (vec![top.to_string(), before, deep], vec![]);
        for step in 0..80 {
            stir(&mut r, step, &mut dirs, &mut files);
            if r.pick(5) == 0 && !files.is_empty() {
                let (file, size) = (&files[r.pick(files.len())], r.pick(5000));
                if links(file) == 1 {
                    fs::write(file, vec![7; size]).unwrap();
                }
            }
            if r.pick(10) == 0 {
                follow(&mut ix, &mut e, top);
            }
        }
        // The last reports may take a moment.
        let same = soon(|| {
            follow(&mut ix, &mut e, top);
            sized(&ix) == sized(&fresh())
        });
        if !same {
            assert_eq!(sized(&ix), sized(&fresh()));
        }
        e.close();
        e.close();
        assert!(!e.is_open());
    });
}

#[test]
fn a_file_is_looked_up_by_the_name_it_has_capitals_and_all() {
    let tmp = TempDir::new();
    fs::write(tmp.0.join("Name.txt"), "abc").unwrap();
    let got = facts(tmp.path(), &["Name.txt", "name.txt", "none.txt", "N*"].map(String::from), &GO);
    assert!(matches!(got[..], [Fact::Here { size: 3, link: false, .. }, Fact::Gone, Fact::Gone, Fact::Unknown]));
}

#[test]
fn a_full_buffer_is_noticed_and_a_folder_that_goes_ends_the_watching() {
    let tmp = TempDir::new();
    let top = tmp.path();
    let long = format!(r"{top}\{}", "0123456789".repeat(20));
    let goes = format!(r"{top}\goes");
    fs::create_dir(&long).unwrap();
    fs::create_dir(&goes).unwrap();
    let mut e = watch(top).unwrap();
    // Each report has a path of about 400 bytes, and each round makes several.
    for i in 0..1200 {
        let p = format!(r"\\?\{long}\{i}");
        fs::write(&p, "x").unwrap();
        fs::remove_file(&p).unwrap();
    }
    assert!(soon(|| e.look().missed) && e.is_open());
    fs::write(format!(r"{top}\after.txt"), "x").unwrap();
    assert!(soon(|| e.look().events.iter().any(|x| x.path == "after.txt")));
    e.close();
    let mut g = watch(&goes).unwrap();
    fs::remove_dir(&goes).unwrap();
    assert!(soon(|| g.look().over));
    // A closed one says that it is over and does nothing else.
    assert!(!g.is_open() && g.look().over && watch(&format!(r"{top}\not here")).is_none());
}

#[test]
fn waiting_ends_when_something_is_reported() {
    let tmp = TempDir::new();
    let (e, other) = (watch(tmp.path()).unwrap(), watch(tmp.path()).unwrap());
    let wake = other.event().unwrap();
    // `wake` belongs to an eye here too, but whoever waits is not told so.
    assert!(!wait_for(wake, &[e.event().unwrap()], 0));
    fs::write(tmp.0.join("f"), "x").unwrap();
    assert!(!wait_for(wake, &[], 5000));
    let quiet = TempDir::new();
    let quiet = watch(quiet.path()).unwrap();
    assert!(wait_for(quiet.event().unwrap(), &[e.event().unwrap()], 5000));
}

#[test]
#[allow(unsafe_code)]
fn the_buffer_of_a_watch_is_not_freed_while_windows_may_still_write_to_it() {
    use windows_sys::Win32::Foundation::{CloseHandle, WAIT_OBJECT_0};
    use windows_sys::Win32::System::IO::CancelIoEx;
    use windows_sys::Win32::System::Memory::{MEM_RELEASE, VirtualFree};
    use windows_sys::Win32::System::Threading::WaitForSingleObject;
    let tmp = TempDir::new();
    let mut e = watch(tmp.path()).unwrap();
    let mem = e.mem;
    let event = e.event().unwrap().as_raw_handle();
    // Another handle stands in for the folder's. Nothing asked of it ends the wait for reports, as with a driver that never says
    // it is done.
    let real = e.dir.replace(open(tmp.path().as_bytes(), 1, SHARE_ALL, BACKUP).unwrap()).unwrap();
    e.close();
    assert!(!e.is_open());
    // Now end it for real. Freeing works only for memory that is still there.
    // SAFETY: this is what `close` left to Windows, and nobody else has it.
    unsafe {
        CancelIoEx(real.as_raw_handle(), mem.cast());
        assert_eq!(WaitForSingleObject(event, 3000), WAIT_OBJECT_0);
        assert_ne!(VirtualFree(mem.cast(), 0, MEM_RELEASE), 0);
        CloseHandle(event);
    }
}
