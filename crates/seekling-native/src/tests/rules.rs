//! What is decided without looking at a disk, or almost.

use super::*;
use crate::journal::last_part;
use crate::probe::unread;
use crate::volume::{is_drive, share_id};
use crate::watch::pulled_out;
use seekling_engine::{Leaf, utc_fields};

#[test]
fn dates_in_a_query_are_local_dates() {
    // Midsummer and midwinter, which differ where clocks change.
    for text in ["dm:2025-01-15", "dm:2025-07-15", "dm:today"] {
        let q = parse("file:", text, 1_766_750_400).unwrap();
        let days: Vec<_> = q.leaves.iter().filter_map(|l| if let Leaf::Date { lo, hi } = l { Some((*lo, *hi)) } else { None }).collect();
        let [(lo, hi)] = days[..] else { panic!("{text}: {days:?}") };
        assert_eq!(hi - lo, 86_399);
        // The day starts at midnight on the clock that the Modified column shows.
        assert_eq!(local_time(utc_fields(lo)).unwrap()[4..7], [0, 0, 0]);
    }
    let open = parse("", "dm:..2025", 1_766_750_400).unwrap();
    assert!(open.leaves.iter().any(|l| matches!(l, Leaf::Date { lo: 1, .. })));
}

#[test]
fn only_dot_and_dot_dot_are_dots() {
    assert!(dots(b".\0") && dots(b".\0.\0"));
    assert!(!dots(b"a\0") && !dots(b".\0a\0"));
    // Lengths that no file system gives.
    assert!(!dots(b".") && !dots(b".\0.") && !dots(b""));
}

#[test]
fn a_folder_name_from_a_buffer_with_an_odd_length_is_refused() {
    let name_in = |b: &[u8]| last_part(b).map(|n| String::from_utf8(n).unwrap());
    assert_eq!(name_in(b"\x04\0\0\0\\\0y\0").unwrap(), "y");
    assert_eq!(name_in(b"\x08\0\0\0\\\0x\0\\\0y\0").unwrap(), "y");
    // The steps back through these would end inside the length, and take a byte of it for the name.
    assert_eq!(name_in(b"\x03\0\0\0a\0b"), None);
    assert_eq!(name_in(b"\x05\0\0\0a\0b\0c"), None);
    // Longer than the buffer, and nothing at all.
    assert_eq!(name_in(b"\x40\0\0\0a\0"), None);
    assert_eq!(name_in(b"\0\0\0\0a\0"), None);
}

#[test]
fn a_reparse_point_is_a_link_unless_it_says_it_is_something_else() {
    // A junction and a symbolic link.
    assert!(is_link(0x410, 0xA000_0003) && is_link(0x400, 0xA000_000C));
    // A cloud folder.
    assert!(!is_link(0x410, 0x9000_001A));
    assert!(is_link(0x410, 0));
    assert!(!is_link(0x10, 0));
}

#[test]
fn an_id_of_all_zeros_or_all_ones_is_no_id() {
    let mut b = [0; 24];
    b[0] = 7;
    assert_eq!(known_id(&b), None);
    b[8..].fill(0xFF);
    assert_eq!(known_id(&b), None);
    b[8] = 1;
    assert_eq!(known_id(&b), Some((7, u128::MAX - 0xFE)));
}

#[test]
fn drives_that_people_pull_out_are_not_watched() {
    assert!(pulled_out(1, 0) && [7, 12, 13, 4].iter().all(|&bus| pulled_out(0, bus)));
    // NVMe, SATA, and RAID.
    assert!(![17, 11, 8].iter().any(|&bus| pulled_out(0, bus)));
    assert!(stays(label(&std::env::var("SystemRoot").unwrap_or(r"C:\Windows".into()))));
}

#[test]
fn a_network_drive_is_known_by_its_share() {
    let a = share_id(r"\Device\LanmanRedirector\;Z:00000000000a1b2c\server\share");
    assert_eq!(a, share_id(r"\Device\LanmanRedirector\;Z:0000000000ffffff\SERVER\Share"));
    assert!(a <= 0xFFFF_FFFF);
    assert_ne!(a, share_id(r"\Device\LanmanRedirector\;Z:00000000000a1b2c\server\other"));
    // Indexes are saved under this number.
    assert_eq!(share_id(""), engine::digest(b"", 0) & 0xFFFF_FFFF);
}

#[test]
fn paths_are_handed_to_windows_as_they_are() {
    for (path, want) in [(r"C:\a.", r"\\?\C:\a."), (r"\\srv\s\a.", r"\\?\UNC\srv\s\a."), (r"\\?\C:\a", r"\\?\C:\a"), (r"\\.\C:", r"\\.\C:")]
    {
        assert_eq!(wide_path(path.as_bytes()), wide(want));
    }
    // Half a surrogate pair, which a name may have, and bytes that are nothing.
    let tail = |b: &[u8]| wide_path(b)[4..].to_vec();
    assert_eq!(tail(b"a\xED\xA0\xBDb"), [0x61, 0xD83D, 0x62, 0]);
    assert_eq!(tail("a😀".as_bytes()), [0x61, 0xD83D, 0xDE00, 0]);
    assert_eq!(tail(b"a\xFFb\xE2\x82"), [0x61, 0xFFFD, 0x62, 0xFFFD, 0]);
}

#[test]
fn other_computers_are_asked_about_a_path_only_when_told_to() {
    // Z: stands for a server here.
    let far = 1 << 25;
    for p in [r"C:\a", r"c:\a", "C:"] {
        assert!(may_ask(p.as_bytes(), far, false));
    }
    for p in [r"\\srv\s\a", r"Z:\a", r"z:\a"] {
        assert!(!may_ask(p.as_bytes(), far, false) && may_ask(p.as_bytes(), far, true));
    }
    // Behind the `\\?\` that Windows is given, some of these would reach a server or a device too.
    for p in [
        "",
        r"UNC\srv\s\a",
        r"GLOBALROOT\Device\Mup\x",
        "C:x",
        r"1:\x",
        r"\x",
        "//srv/s",
        r"\\?\UNC\srv\s",
        r"\\.\pipe\x",
        r"C:\a.txt:b",
        r"\\srv\s\a:b",
    ] {
        assert!(!may_ask(p.as_bytes(), far, false) && !may_ask(p.as_bytes(), far, true));
    }
}

#[test]
fn only_a_drive_letter_has_a_journal() {
    assert!(!["", "C", r"C:\", "1:", r"UNC\srv\s", "NUL"].iter().any(|no| is_drive(no)));
    assert!(is_drive("C:") && is_drive("z:"));
    // Behind `\\.\` this one opens, as a share of a server would.
    assert!(open_journal("NUL").is_none());
}

#[test]
fn links_and_what_is_only_in_a_cloud_are_not_read() {
    // A symbolic link, a junction and one that doesn't say; then a plain file and one that OneDrive keeps here.
    let no = [(0x420, 0xA000_000C), (0x410, 0xA000_0003), (0x420, 0), (0x10, 0), (0x40_0020, 0), (0x1020, 0), (0x4_0020, 0)];
    assert!(no.iter().all(|&(attrs, tag)| unread(attrs, tag)));
    assert!(!unread(0x20, 0) && !unread(0x420, 0x9000_001A));
    // The system drive is on this computer.
    assert!(far_letters() & 4 == 0 && far_letters() >> 26 == 0);
}
