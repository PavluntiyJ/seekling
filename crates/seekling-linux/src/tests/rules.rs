//! What needs no files.

use crate::follow::{rest, worn};
use crate::kernel::{Report, reports, zone_offset};
use crate::mounts::parse_mounts;
use crate::parse;
use crate::probe::{PDF_KEEPS, ROOM, Room, pdf_needs};
use crate::scan::{is_layers, outermost, path_of};
use crate::serve::{countable, escape, fields, rows_now};
use crate::time::to_utc;
use seekling_engine::*;
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
use std::time::Duration;

#[test]
fn mounts_are_read_escapes_and_all() {
    let text = br"22 1 0:20 / / rw,noatime shared:1 - btrfs /dev/a rw
23 22 0:21 / /proc rw - proc proc rw
24 22 0:22 / /mnt/my\040disk\134 rw shared:2 master:1 - ext4 /dev/b rw
25 22 0:23 / /srv rw - ext4 /dev/c rw
26 22 0:24 / /srv rw - nfs4 host:/x rw
short - line

27 22 0:25 / /odd\9 rw -
28 22 0:26 / /end\04 rw - xfs /dev/d rw";
    let got: Vec<String> =
        parse_mounts(text).iter().map(|m| format!("{}={}:{}", String::from_utf8_lossy(&m.at), m.fs, m.local())).collect();
    // The later mount on `/srv` covers the earlier one.
    assert_eq!(got, ["/=btrfs:true", "/proc=proc:false", r"/mnt/my disk\=ext4:true", "/srv=nfs4:false", r"/end\04=xfs:true"]);
}

#[test]
fn container_layers_are_known_by_the_end_of_their_path() {
    assert!(is_layers(b"/mnt/win/ProgramData/Microsoft/Windows/Containers/Layers"));
    assert!(!is_layers(b"/mnt/win/ProgramData/Microsoft/Windows/Containers"));
    assert!(!is_layers(b"/mnt/win/ProgramData/Microsoft/Windows/Containers/Layers2"));
    assert!(!is_layers(b"/x"));
}

#[test]
fn a_folder_in_another_one_is_scanned_once() {
    let all = |roots: &[&str]| {
        let roots: Vec<Vec<u8>> = roots.iter().map(|&r| r.into()).collect();
        outermost(&roots).iter().map(|r| String::from_utf8_lossy(r).into_owned()).collect::<Vec<_>>().join(" ")
    };
    assert_eq!(all(&["/a/b", "/a", "/ab", "/a"]), "/a /ab");
    assert_eq!(all(&["/a", "/", "/b"]), "/");
    assert_eq!(all(&[]), "");
}

#[test]
fn an_index_from_windows_keeps_its_separators() {
    let mut b = Builder::new();
    assert!(b.add(5, 5, 5, F_DIR, 0, 0, b"C:") && b.add(16, 1, 5, 0, 0, 0, b"a.txt"));
    assert_eq!(path_of(&b.finish(), 1), br"C:\a.txt");
}

#[test]
fn reports_are_taken_apart_and_a_broken_one_ends_them() {
    let mut b = Vec::new();
    for word in [7u32, 0x100, 0, 4] {
        b.extend(word.to_ne_bytes());
    }
    b.extend(b"ab\0\0");
    assert_eq!(reports(&b[..19]), []);
    let good = Report { wd: 7, mask: 0x100, name: b"ab".to_vec() };
    b.extend([0; 12]);
    b.extend(u32::MAX.to_ne_bytes());
    assert_eq!(reports(&b), [good]);
}

#[test]
fn the_rest_between_scans_has_limits() {
    let ms = |took| rest(Duration::from_millis(took)).as_millis();
    assert_eq!([0, 50, 51, 6_000, 3_600_000].map(ms), [500, 500, 510, 60_000, 60_000]);
}

fn rows_named(names: impl Iterator<Item = Vec<u8>>) -> Index {
    let mut b = Builder::new();
    assert!(b.add(ROOT_REC, 0, ROOT_REC, F_DIR, 0, 0, b"r"));
    for (i, name) in names.enumerate() {
        assert!(b.add(16 + i as u32, 0, ROOT_REC, 0, 0, 0, &name));
    }
    b.finish()
}

#[test]
fn an_index_is_worn_once_much_of_it_is_dead() {
    let mut ix = rows_named((0..9_000).map(|_| b"f".to_vec()));
    let gone = |from: u32, to: u32| (from..to).map(|i| Change::Gone(16 + i)).collect::<Vec<_>>();
    ix.apply(&gone(0, 8_300));
    assert!(!worn(&ix));
    ix.apply(&gone(8_300, 8_900));
    assert!(worn(&ix) && !worn(&ix.compact()));
}

#[test]
fn results_keep_their_place_when_rows_get_other_numbers() {
    let mut ix = rows_named((b'a'..=b'e').map(|c| vec![c]));
    ix.apply(&[Change::Gone(17)]);
    let now = ix.compact();
    let names: Vec<&[u8]> = rows_now(&now, &[19, 17, 18]).iter().map(|&r| now.name(r as usize)).collect();
    assert_eq!(names, [b"d", b"c"]);
}

#[test]
fn fields_survive_the_pipe_whatever_is_in_a_name() {
    let mut line = Vec::new();
    escape(b"a\tb\nc\\t\xFF", &mut line);
    assert_eq!(line, b"a\\tb\\nc\\\\t\xFF");
    line.extend(b"\t\tlast\\");
    assert_eq!(fields(&line), [&b"a\tb\nc\\t\xFF"[..], b"", b"last\\"]);
    assert_eq!(fields(b""), [b""]);
}

#[test]
fn only_paths_that_can_be_told_apart_are_counted() {
    assert_eq!(countable(b"/home/a b").as_deref(), Some(r"\home\a b"));
    for bad in [&b""[..], b"home", br"/a\b", b"/a\nb", b"/\xFF"] {
        assert_eq!(countable(bad), None);
    }
}

#[test]
fn a_local_time_is_understood_on_every_day() {
    // Noon on every day of 2026, so on both sides of each change of the clock.
    for day in 0..365 {
        let utc = 1_767_225_600 + day * 86_400 + 43_200;
        assert_eq!(to_utc((utc + zone_offset(utc)) as u32), utc as u32);
    }
}

#[test]
fn a_day_is_a_local_one_for_every_kind_of_date() {
    // The first of July 2026, as if it were UTC.
    let start = to_utc(1_782_864_000);
    let want = (start, start + 86_399);
    for late in ["dc", "da"] {
        let q = parse("", &format!("dm:2026-07-01 {late}:2026-07-01")).unwrap();
        assert!(q.leaves.iter().any(|l| matches!(*l, Leaf::Date { lo, hi } if (lo, hi) == want)));
        assert!(matches!(q.late[0].ask, Ask::Created { lo, hi } | Ask::Accessed { lo, hi } if (lo, hi) == want));
    }
}

#[test]
fn there_is_always_room_for_one_document_of_any_size() {
    assert!(pdf_needs(PDF_MAX_FILE) <= ROOM && MAX_PACKED + MAX_PART <= ROOM);
    assert!(pdf_needs(1000) == 1_033_000 && pdf_needs(1_048_576) == 1_048_576 + PDF_KEEPS);
}

#[test]
fn no_more_room_is_lent_than_there_is() {
    let room = Room::new(10);
    let out = AtomicUsize::new(0);
    std::thread::scope(|s| {
        for need in [3, 7, 10, 1, 6, 4, 10, 2] {
            let (room, out) = (&room, &out);
            s.spawn(move || {
                for _ in 0..200 {
                    let _lent = room.lend(need);
                    assert!(out.fetch_add(need, SeqCst) + need <= 10);
                    out.fetch_sub(need, SeqCst);
                }
            });
        }
    });
    // All of it came back.
    drop(room.lend(10));
}
