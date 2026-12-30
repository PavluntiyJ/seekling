//! Scans and searches of real files.

use super::{TempDir, found, index};
use crate::mounts::Mount;
use crate::scan::{Rules, path_of, real_path, scan};
use crate::time::turned;
use crate::{find, parse, write_whole};
use seekling_engine::{ALIKE_FILES, ALIKE_SEARCHES, alike_names, load, save};
use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::Path;
use std::sync::atomic::AtomicBool;

#[test]
fn a_folder_is_scanned_with_every_name_that_linux_allows() {
    let tmp = TempDir::new();
    let top = tmp.top();
    for d in ["src", "src/main", "src_old", ".git"] {
        tmp.dir(d);
    }
    for f in ["File", "file", r"a\b", "src/main/report.txt", "src_old/x", ".git/config", "Übersicht_ДАННЫЕ"] {
        tmp.put(f, "12345");
    }
    fs::hard_link(tmp.at("File"), tmp.at("twin")).unwrap();
    // Not UTF-8.
    let odd = [tmp.at("bad").as_bytes(), b"\xFF"].concat();
    fs::hard_link(tmp.at("File"), crate::as_path(&odd)).unwrap();
    // One link to the folder it is in, one out of the tree, and one to nothing.
    symlink(".", tmp.at("src/loop")).unwrap();
    symlink("/", tmp.at("out")).unwrap();
    symlink("nowhere", tmp.at("lost")).unwrap();
    let ix = index(top, &[]);
    let rows = |q: &str| find(&ix, &parse("", q).unwrap()).0;
    assert_eq!(rows("bad").iter().map(|&r| path_of(&ix, r as usize)).collect::<Vec<_>>(), [odd]);
    assert_eq!(rows("exact:file").iter().map(|&r| ix.size[r as usize]).collect::<Vec<_>>(), [5, 5]);
    let all = ".git .git/config File a\\b bad\u{FFFD} file lost out src src/loop src/main src/main/report.txt src_old src_old/x twin \
               Übersicht_ДАННЫЕ";
    for (q, want) in [
        ("", all),
        ("case:File", "File"),
        (r"exact:a\b", r"a\b"),
        ("данные", "Übersicht_ДАННЫЕ"),
        ("src/main", "src/main src/main/report.txt"),
        (&format!("path:{top}/src/"), "src/loop src/main src/main/report.txt"),
        ("infolder:src", "src/loop src/main src/main/report.txt"),
        (&format!("parent:{top}/src"), "src/loop src/main"),
        ("attrib:h", ".git"),
        ("attrib:l", "lost out src/loop"),
        ("main/*", ""),
    ] {
        assert_eq!(found(&ix, top, q), want, "{q}");
    }
}

#[test]
fn other_file_systems_and_container_layers_are_listed_but_not_entered() {
    let tmp = TempDir::new();
    let top = tmp.top();
    fs::create_dir_all(tmp.at("ProgramData/Microsoft/Windows/Containers/Layers/one")).unwrap();
    for d in ["far", "near"] {
        tmp.dir(d);
        tmp.put(&format!("{d}/in"), "");
    }
    // The folder the scan starts in is entered whatever it is.
    let mount = |at: &str, fs: &str| Mount { at: at.into(), fs: fs.into() };
    let mounted = [mount(top, "tmpfs"), mount(&tmp.at("far"), "nfs4"), mount(&tmp.at("near"), "ext4")];
    let ix = index(top, &mounted);
    assert_eq!(found(&ix, top, "infolder:Containers"), "ProgramData/Microsoft/Windows/Containers/Layers");
    assert_eq!(found(&ix, top, "<far | near | exact:in>"), "far near near/in");
}

#[test]
fn a_folder_that_cannot_be_opened_is_counted_and_links_are_followed_only_at_the_start() {
    let tmp = TempDir::new();
    tmp.dir("a");
    tmp.put("a/in", "");
    symlink("a", tmp.at("b")).unwrap();
    let real = |name: &str| real_path(tmp.at(name).as_bytes()).ok();
    assert_eq!(real("b"), Some(tmp.at("a").into_bytes()));
    assert!(real("a/in").is_none() && real("none").is_none());
    // Not resolved first, as if the folder had been replaced by a link meanwhile.
    let denied = |name: &str| scan(&[tmp.at(name).into()], &Rules::once(&[]), &AtomicBool::new(false)).denied;
    assert_eq!([denied("b"), denied("none"), denied("a")], [1, 1, 0]);
}

#[test]
fn a_saved_index_loads_again_and_dates_are_local_ones() {
    let tmp = TempDir::new();
    tmp.put("now", "");
    let ix = load(&save(&index(tmp.top(), &[]))).unwrap();
    assert_eq!(found(&ix, tmp.top(), "now dm:today"), "now");
}

#[test]
fn contents_and_dates_are_read_from_the_disk_but_not_through_links() {
    let tmp = TempDir::new();
    tmp.put("utf8.txt", "Привет, Needle here");
    // The same word in Windows-1251.
    tmp.put("old.txt", b"\xCF\xF0\xE8\xE2\xE5\xF2");
    // Across the edge of two blocks.
    tmp.put("far.bin", ["x".repeat(1_048_573), "needle".into()].concat());
    tmp.put("none.txt", "");
    tmp.dir("needle");
    symlink("utf8.txt", tmp.at("link.txt")).unwrap();
    let ix = index(tmp.top(), &[]);
    for (q, want) in [
        ("content:needle", "far.bin utf8.txt"),
        ("content:привет", "old.txt utf8.txt"),
        ("utf8content:привет", "utf8.txt"),
        ("ext:txt !content:needle", "none.txt old.txt"),
        ("ext:txt da:>2000", "link.txt none.txt old.txt utf8.txt"),
        ("ext:txt dc:<1990", ""),
    ] {
        assert_eq!(found(&ix, tmp.top(), q), want, "{q}");
    }
}

/// A document with this text, in an archive that doesn't pack it.
fn document(text: &str) -> Vec<u8> {
    let mut crc = u32::MAX;
    for b in text.bytes() {
        crc ^= u32::from(b);
        for _ in 0..8 {
            crc = if crc & 1 == 1 { crc >> 1 ^ 0xEDB8_8320 } else { crc >> 1 };
        }
    }
    let (name, len) = ("word/document.xml", (text.len() as u32).to_le_bytes());
    let same = [&[0; 8][..], &(!crc).to_le_bytes(), &len, &len, &(name.len() as u16).to_le_bytes()].concat();
    let part = [&b"PK\x03\x04\x14\0"[..], &same, &[0; 2], name.as_bytes(), text.as_bytes()].concat();
    let dir = [&b"PK\x01\x02\x14\0\x14\0"[..], &same, &[0; 16], name.as_bytes()].concat();
    let (long, at) = ((dir.len() as u32).to_le_bytes(), (part.len() as u32).to_le_bytes());
    [&part[..], &dir, b"PK\x05\x06\0\0\0\0\x01\0\x01\0", &long, &at, &[0; 2]].concat()
}

#[test]
fn documents_and_pdf_files_are_read_and_damaged_ones_are_unknown() {
    let tmp = TempDir::new();
    let pdf = "%PDF-1.4\n1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n2 0 obj\n<< /Type /Pages /Kids [3 0 R] /Count 1 >>\nendobj\n\
        3 0 obj\n<< /Type /Page /Parent 2 0 R /Contents 4 0 R >>\nendobj\n4 0 obj\n<< /Length 24 >>\nstream\nBT (needle and more) Tj ET\n\
        endstream\nendobj\ntrailer\n<< /Root 1 0 R >>\n%%EOF\n";
    tmp.put("a.docx", document("<w:t>nee</w:t><w:t>dle</w:t>"));
    tmp.put("b.docx", "needle, but no archive");
    tmp.put("c.pdf", pdf);
    tmp.put("d.pdf", "%PDF-1.4 needle");
    // Western text from before Unicode, with a letter that has no capital there.
    tmp.put("e.txt", b"Gr\xFC\xDFe");
    let ix = index(tmp.top(), &[]);
    for (q, want) in [("content:needle", "a.docx c.pdf"), ("!content:needle file:", "e.txt"), ("content:grüße", "e.txt")] {
        assert_eq!(found(&ix, tmp.top(), q), want, "{q}");
    }
}

#[test]
fn a_pipe_does_not_hold_up_a_search() {
    let tmp = TempDir::new();
    let made = std::process::Command::new("mkfifo").arg(tmp.at("pipe")).status().unwrap();
    assert!(made.success());
    tmp.put("file", "x");
    assert_eq!(found(&index(tmp.top(), &[]), tmp.top(), "content:x"), "file");
}

#[test]
fn searches_find_what_they_find_on_windows() {
    let tmp = TempDir::new();
    for (name, text) in ALIKE_FILES {
        match name.strip_suffix('/') {
            Some(dir) => tmp.dir(dir),
            None => tmp.put(name, text),
        }
    }
    let ix = index(tmp.top(), &[]);
    let under = String::from_utf8(turned(tmp.at("").as_bytes())).unwrap();
    for (q, want) in ALIKE_SEARCHES {
        assert_eq!(alike_names(&ix, &find(&ix, &parse("", q).unwrap()).0, &under), want, "{q}");
    }
}

#[test]
fn a_file_is_replaced_whole_and_only_the_user_can_read_it() {
    let tmp = TempDir::new();
    let file = tmp.at("a");
    tmp.put("a", "old");
    fs::set_permissions(&file, fs::Permissions::from_mode(0o644)).unwrap();
    for text in ["first", "second and longer", ""] {
        write_whole(Path::new(&file), text.as_bytes()).unwrap();
        assert_eq!(fs::read_to_string(&file).unwrap(), text);
        assert_eq!(fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o600);
    }
    tmp.dir("folder");
    assert!(write_whole(Path::new(&tmp.at("folder")), b"x").is_err());
    assert!(write_whole(Path::new(&tmp.at("none/a")), b"x").is_err());
    // Nothing half done stays behind.
    assert_eq!(fs::read_dir(tmp.top()).unwrap().count(), 2);
}
