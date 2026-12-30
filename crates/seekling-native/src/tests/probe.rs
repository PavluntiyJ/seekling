//! What is asked of files.

use super::*;
use crate::probe::{BLOCK, needle, pdf_holds_within};
use seekling_engine::{ALIKE_FILES, ALIKE_SEARCHES, Encoding, alike_names, count_bits, find_bits, pick};
use std::os::windows::fs::OpenOptionsExt;

fn probed(query: &str, path: &str) -> bool {
    Probe::new(&parse("", query, now()).unwrap()).passes(path.as_bytes(), &AtomicU64::new(1), 1)
}

/// Neither with the text nor without it.
fn unknown(word: &str, path: &str) -> bool {
    !probed(&format!("content:{word}"), path) && !probed(&format!("!content:{word}"), path)
}

#[test]
fn files_are_asked_for_their_contents_and_dates() {
    let tmp = TempDir::new();
    let top = tmp.path();
    let at = |name: &str| format!(r"{top}\{name}");
    // The text lies across the edge of two blocks, and at the very end.
    let mut b = vec![b'x'; BLOCK * 2 + 100];
    b[BLOCK + 3..BLOCK + 9].copy_from_slice(b"needle");
    let end = b.len() - 3;
    b[end..].copy_from_slice(b"end");
    let (big, small, empty) = (at("big"), at("small.txt"), at("empty"));
    fs::write(&big, b).unwrap();
    fs::write(&small, "Много слов").unwrap();
    fs::write(&empty, "").unwrap();
    for shift in 0..16 {
        let mut b = vec![b'x'; BLOCK + 40];
        b[BLOCK + shift..BLOCK + shift + 6].copy_from_slice(b"needle");
        fs::write(at("edge"), b).unwrap();
        assert!(probed("content:NEEDLE", &at("edge")));
    }
    assert!(probed("content:needle", &big) && probed("content:end", &big) && !probed("content:needles", &big));
    assert!(probed("content:\"МНОГО С\"", &small) && !probed("!content:много", &small) && probed("!content:мало", &small));
    assert!(!probed("content:a", &empty) && probed("!content:a", &empty));
    // What can't be read passes neither way.
    assert!(unknown("a", top) && unknown("a", &at("none")));
    // Another program has it open for itself alone.
    let held = fs::OpenOptions::new().read(true).share_mode(0).open(&small).unwrap();
    assert!(!probed("content:много", &small) && !probed("!content:мало", &small));
    drop(held);
    for word in ["dc", "da"] {
        let new = format!("{word}:>=yesterday");
        let old = format!("{word}:<2020");
        assert!(probed(&new, &big) && probed(&new, top) && !probed(&new, &at("none")));
        assert!(!probed(&old, &big) && probed(&format!("!{old}"), &big));
    }
    assert!(probed("dc:>=yesterday content:needle", &big) && !probed("dc:<2020 content:needle", &big));
    // A newer search has started.
    let q = parse("", "content:needle", 0).unwrap();
    assert!(!Probe::new(&q).passes(big.as_bytes(), &AtomicU64::new(2), 1));
}

fn crc32(b: &[u8]) -> u32 {
    !b.iter().fold(!0, |c, &x| (0..8).fold(c ^ u32::from(x), |c, _| if c & 1 != 0 { 0xEDB8_8320 ^ c >> 1 } else { c >> 1 }))
}

/// A ZIP archive with these parts, packed the usual way.
fn zipped(parts: &[(&str, &str)]) -> Vec<u8> {
    let (mut out, mut dir) = (Vec::new(), Vec::new());
    for (name, text) in parts {
        let at = out.len() as u32;
        let data = miniz_oxide::deflate::compress_to_vec(text.as_bytes(), 6);
        let mut same: Vec<u8> = [0u16, 8, 0, 0].iter().flat_map(|v| v.to_le_bytes()).collect();
        same.extend([crc32(text.as_bytes()), data.len() as u32, text.len() as u32].iter().flat_map(|v| v.to_le_bytes()));
        same.extend((name.len() as u16).to_le_bytes());
        // The two lists may say different things about the extra field.
        out.extend([&b"PK\x03\x04\x14\0"[..], &same, &[3, 0], name.as_bytes(), &[0; 3], &data].concat());
        dir.extend([&b"PK\x01\x02\x14\0\x14\0"[..], &same, &[0; 12], &at.to_le_bytes(), name.as_bytes()].concat());
    }
    let n = (parts.len() as u16).to_le_bytes();
    let (len, at) = ((dir.len() as u32).to_le_bytes(), (out.len() as u32).to_le_bytes());
    [&out[..], &dir, b"PK\x05\x06\0\0\0\0", &n, &n, &len, &at, &[0; 2]].concat()
}

#[test]
fn documents_and_old_text_files_are_read() {
    let tmp = TempDir::new();
    let put = |name: &str, b: &[u8]| {
        fs::write(tmp.0.join(name), b).unwrap();
        format!(r"{}\{name}", tmp.path())
    };
    let word = "<w:t>При</w:t><w:t>вет, word</w:t>";
    let docx = put("a.docx", &zipped(&[("word/document.xml", word), ("word/media/x.png", "needle")]));
    let zip = put("a.zip", &zipped(&[("word/document.xml", "<w:t>word word word word word word</w:t>")]));
    assert!(probed("content:ПРИВЕТ", &docx) && !probed("!content:привет", &docx));
    assert!(!probed("content:needle", &docx) && probed("!content:needle", &docx) && !probed("content:\"word word\"", &zip));
    assert!(unknown("word", &put("bad.docx", b"word, but no archive")) && unknown("word", &put("empty.docx", b"")));
    // "Привет" in code page 1251, in both cases.
    let old = put("old.txt", &[0xCF, 0xF0, 0xE8, 0xE2, 0xE5, 0xF2]);
    assert!(probed("content:привет", &old) && probed("content:ПРИВЕТ", &old) && !probed("content:приказ", &old));
    // A letter that isn't in the page must not become one that looks like it.
    let like = put("like.txt", b"Hello L");
    assert!(!probed("content:Ł", &like));
    // One that is in no code page can't be in the file, which is an answer.
    assert!(!probed("ansicontent:😀", &like) && probed("!ansicontent:😀", &like));
}

const PDF: &str = "%PDF-1.4\n1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n2 0 obj\n<< /Type /Pages /Kids [3 0 R] /Count 1 >>\nendobj\n\
    3 0 obj\n<< /Type /Page /Parent 2 0 R /Contents 4 0 R >>\nendobj\n4 0 obj\n<< /Length 26 >>\nstream\nBT (Seekling PDF test) Tj ET\n\
    endstream\nendobj\ntrailer\n<< /Root 1 0 R >>\n%%EOF\n";

#[test]
fn pdf_files_are_read_and_files_have_times_and_a_stamp() {
    assert!(is_far(r"\\server\share\docs") && !is_far(r"C:\docs") && !is_far(""));
    let tmp = TempDir::new();
    let put = |name: &str, b: &[u8]| {
        fs::write(tmp.0.join(name), b).unwrap();
        format!(r"{}\{name}", tmp.path())
    };
    let pdf = put("sample.pdf", PDF.as_bytes());
    assert!(probed("content:\"seekling pdf\"", &pdf) && !probed("content:absent", &pdf));
    // Pages can be damaged, and then nobody knows what is missing.
    assert!(unknown("seekling", &put("bad.pdf", b"%PDF-1.4 Seekling")));
    // With an encoding the bytes count, not the text.
    assert!(probed("utf8content:endstream", &pdf) && !probed("content:endstream", &pdf));
    let be = put("be.txt", &[0, 0x41, 0, 0x62]);
    assert!(probed("utf16becontent:ab", &be) && !probed("utf16content:ab", &be));
    let (made, read) = file_times(&pdf).unwrap();
    assert!(made > 1_700_000_000 && read >= made);
    let was = file_stamp(&pdf);
    assert_eq!(was.unwrap().0, PDF.len() as u64);
    put("sample.pdf", b"%PDF-");
    let none = format!(r"{}\none", tmp.path());
    assert!(file_stamp(&pdf) != was && file_stamp(&none).is_none() && file_times(&none).is_none());
}

#[test]
fn a_pdf_file_over_the_limit_is_not_read() {
    let tmp = TempDir::new();
    let path = format!(r"{}\a.pdf", tmp.path());
    fs::write(&path, PDF).unwrap();
    let n = needle(b"seekling", Encoding::Auto);
    let len = PDF.len() as u64;
    assert_eq!(pdf_holds_within(path.as_bytes(), len, &n), Some(true));
    assert_eq!(pdf_holds_within(path.as_bytes(), len - 1, &n), None);
}

#[test]
fn links_are_not_read_wherever_they_lead() {
    let tmp = TempDir::new();
    let (real, link) = (format!(r"{}\real.txt", tmp.path()), format!(r"{}\link.txt", tmp.path()));
    fs::write(&real, "needle").unwrap();
    assert!(probed("content:needle", &real));
    // Windows allows this only to some users; what decides is checked for all in `rules`.
    if std::os::windows::fs::symlink_file(&real, &link).is_ok() {
        assert!(unknown("needle", &link));
    }
}

#[test]
fn searches_find_what_they_find_on_linux() {
    let tmp = TempDir::new();
    let top = tmp.path();
    for (name, text) in ALIKE_FILES {
        let path = format!(r"{top}\{}", name.replace('/', r"\"));
        if let Some(dir) = path.strip_suffix('\\') { fs::create_dir(dir).unwrap() } else { fs::write(path, text).unwrap() }
    }
    // With the folder's own path as the label the paths in the index are real ones.
    let ix = scan(top, top, false, &GO).0.finish();
    let stamp = AtomicU64::new(1);
    let mut wrong = Vec::new();
    for (text, want) in ALIKE_SEARCHES {
        let q = parse("", text, now()).unwrap();
        let bits = find_bits(&ix, &q, &stamp, 1);
        let mut found = pick(&bits, &ix, count_bits(&bits), &stamp, 1);
        if !q.late.is_empty() {
            let probe = Probe::new(&q);
            found.retain(|&r| {
                let mut p = Vec::new();
                ix.path_into(r as usize, &mut p);
                probe.passes(&p, &stamp, 1)
            });
        }
        if q.dupe != 0 {
            found = ix.dupes(&found, q.dupe);
        }
        if q.limit > 0 {
            found.truncate(q.limit as usize);
        }
        let got = alike_names(&ix, &found, &format!("{top}\\"));
        if got != want {
            wrong.push(format!("{text} finds {got} and not {want}"));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}
