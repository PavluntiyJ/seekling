//! The shortcuts for many rows must say the same as the plain way, row by row.
use super::*;
use crate::text::fold_text;
use std::cmp::Ordering;

/// More than one chunk of files and folders, with the endings that are easy to get wrong.
fn crowd() -> Index {
    const TAILS: [&str; 16] = [
        ".gz",
        ".tar.gz",
        ".TAR.GZ",
        ".zip",
        ".Zip",
        ".zip.",
        ".zi",
        "zip",
        ".pdf",
        ".blood",
        ".\u{212A}ey",
        ".key",
        ".z\u{130}p",
        ".д",
        ".longending",
        "",
    ];
    const STEMS: [&str; 6] = ["shader", "Report", "данные", ".", "a shade", "KIWI \u{212A}iwi"];
    let mut t = Tape(7);
    let mut b = Builder::new();
    let _ = b.add(5, 5, 5, F_DIR, 0, 0, b"X:");
    for i in 1..20_000u32 {
        let x = t.next() as usize;
        let up = if i < 9 { 5 } else { 100 + t.pick(i as usize / 8) as u32 * 8 + 1 };
        let name = format!("{}{}{}", STEMS[x % 6], (x >> 8) % 50, TAILS[(x >> 20) % 16]);
        let _ = b.add(100 + i, 1, up, if i % 8 == 1 { F_DIR } else { 0 }, 0, 0, name.as_bytes());
    }
    let mut ix = b.finish();
    // Some rows are gone.
    ix.apply(&(0..200).map(|i| Change::Gone(100 + i * 80 + 2)).collect::<Vec<_>>());
    ix
}

/// The rows a search finds are those that `want` takes, and there are some.
fn agrees(ix: &Index, text: &str, want: impl Fn(usize) -> bool) {
    let found = bits(ix, &parse(text, T0).unwrap());
    let mut hits = 0;
    for i in 0..ix.len() {
        let want = !ix.is_dead(i) && want(i);
        hits += usize::from(want);
        assert_eq!(has(&found, i), want, "{text}, {}", ix.path(i));
    }
    assert!(hits > 0, "{text}");
}

fn low(bytes: &[u8]) -> String {
    String::from_utf8(fold_text(bytes)).unwrap()
}

#[test]
fn ext_over_many_rows_agrees_with_every_name() {
    let ix = crowd();
    for list in
        ["zip", "gz", "tar.gz", "tar.gz;zip", "zip;pdf;key", "key;zip", "key", "zip.;zi", "blood;longending", "д", "д;zip", "longending"]
    {
        let ends = |name: &str| list.split(';').any(|e| name.ends_with(&format!(".{e}")));
        // Few rows take another way than many.
        for more in ["", "report1"] {
            agrees(&ix, &format!("ext:{list} {more}"), |i| {
                let name = low(ix.name(i));
                !ix.is_dir(i) && ends(&name) && name.contains(more)
            });
        }
    }
}

#[test]
fn path_over_many_rows_agrees_with_every_path() {
    let ix = crowd();
    let paths: Vec<String> = (0..ix.len()).map(|i| low(ix.path(i).as_bytes())).collect();
    for term in ["shader4", "kiwi", "данные1", r"zip\rep", "x:", r"\shader1", r"gz\a shade2"] {
        agrees(&ix, &format!("path:\"{term}\""), |i| paths[i].contains(term));
        agrees(&ix, &format!("path:\"{term}\" ext:pdf"), |i| paths[i].contains(term) && !ix.is_dir(i) && paths[i].ends_with(".pdf"));
    }
}

#[test]
fn many_names_sort_as_they_do_one_by_one() {
    let mut t = Tape(11);
    let mut b = Builder::new();
    let _ = b.add(5, 5, 5, F_DIR, 0, 0, b"X:");
    for i in 1..6000 {
        let x = t.next() as usize;
        // Long shared beginnings, names that end inside a block of eight bytes, and many that are equal.
        let name = match x % 5 {
            0 => format!("Same Beginning Of A Long Name {}", (x >> 8) % 90),
            1 => "same beginning of a long name".into(),
            2 => "SAME BEGINNING"[..1 + (x >> 8) % 14].into(),
            3 => format!("same beg\u{1}{}", (x >> 8) % 9),
            _ => ((x >> 8) % 3000).to_string(),
        };
        let _ = b.add(100 + i, 1, 5, 0, 0, 0, name.as_bytes());
    }
    let ix = b.finish();
    let mut rows: Vec<u32> = (0..ix.len() as u32).collect();
    ix.sort_names(&mut rows);
    assert_eq!(rows.len(), ix.len());
    for w in rows.windows(2) {
        let c = cmp_fold(ix.name(w[0] as usize), ix.name(w[1] as usize));
        assert!(c == Ordering::Less || (c == Ordering::Equal && w[0] < w[1]));
    }
}

#[test]
fn text_is_found_at_every_place_in_a_block_and_at_its_end() {
    // The last one has a letter whose two cases differ in length.
    for (text, other) in [("Needle", "nEEDLE"), ("x", "X"), ("Привет", "пРИВЕТ"), ("a\u{2C65}b", "A\u{23A}B")] {
        let n = Needle::new(text.as_bytes());
        for lead in 0..70 {
            for rest in [0, 1, 30, 31, 32, 33, 70] {
                let hay = [&vec![b'.'; lead], other.as_bytes(), &vec![b'.'; rest]].concat();
                assert!(n.found(&hay));
                // All but its last byte, which could be read past the end.
                assert!(!n.found(&hay[..lead + other.len() - 1]));
            }
        }
    }
}
