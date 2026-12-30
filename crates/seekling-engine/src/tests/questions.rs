//! Writes the questions for `examples/answers.rs` and its twin in Blood: what the tests are made of, and much that only looks
//! random. `experiments/parity/run.ps1` runs it.

use super::follow::Disk;
use super::*;
use std::fs::File;
use std::io::{BufWriter, Write};

struct Questions(BufWriter<File>);

impl Questions {
    fn ask(&mut self, kind: u8, what: impl AsRef<[u8]>) {
        let what = what.as_ref();
        self.0.write_all(&[kind]).unwrap();
        self.0.write_all(&(what.len() as u32).to_le_bytes()).unwrap();
        self.0.write_all(what).unwrap();
    }
}

fn block(b: impl AsRef<[u8]>) -> Vec<u8> {
    [&(b.as_ref().len() as u32).to_le_bytes(), b.as_ref()].concat()
}

/// Any of these.
fn any<'a>(t: &mut Tape, of: &[&'a str]) -> &'a str {
    of[t.pick(of.len())]
}

const PIECES: [&str; 48] = [
    "a",
    "B",
    "report",
    "Report",
    "Ä",
    ".txt",
    ".TXT",
    "x1",
    "_",
    "ab",
    "Zz",
    "é",
    "É",
    " ",
    ".",
    "-",
    "данные",
    "ДАННЫЕ",
    "Ё",
    "ß",
    "ẞ",
    "İ",
    "ı",
    "\u{212A}",
    "ſ",
    "Σ",
    "ς",
    "σ",
    "😀",
    "\u{10400}",
    "ǅ",
    "ﬁ",
    "e\u{301}",
    ".tar.gz",
    ".pdf",
    ".mp3",
    ".jpg",
    ".zip",
    ".docx",
    "main",
    "backup",
    "(1)",
    "7",
    "2024",
    "[",
    "~",
    "\u{1}",
    "日本語",
];

/// A name that a file can have on some system, sometimes with bytes that are no text.
fn odd_name(t: &mut Tape) -> Vec<u8> {
    let mut out: Vec<u8> = Vec::new();
    for _ in 0..1 + t.pick(5) {
        out.extend(any(t, &PIECES).as_bytes());
    }
    if t.flip(12) {
        // Half a pair of UTF-16, as NTFS allows.
        out.extend([0xED, 0xA0 + t.pick(32) as u8, 0x80 + t.pick(64) as u8]);
        out.extend(any(t, &PIECES).as_bytes());
    }
    if t.flip(60) {
        out.extend(b"long name ".repeat(24));
    }
    out
}

fn odd_row(t: &mut Tape, rec: u32, parent: u32) -> Row {
    let dir = t.flip(3);
    let flags =
        [F_DIR, F_HIDDEN, F_SYSTEM].iter().fold(0, |f, &x| if t.flip(6) && x != F_DIR { f | x } else { f }) | if dir { F_DIR } else { 0 };
    let size = match t.pick(6) {
        _ if dir => 0,
        0 => 0,
        1 => t.pick(5000) as u64,
        2 => 1024 << t.pick(25),
        3 => t.next() >> 1,
        _ => t.next() >> (30 + t.pick(30)),
    };
    let mtime = if t.flip(8) { t.pick(3) as u32 } else { 1_500_000_000 + t.pick(270_000_000) as u32 };
    Row { rec, seq: 1 + t.pick(3) as u16, parent, flags, size, mtime, name: odd_name(t) }
}

fn odd_index(t: &mut Tape, rows: u32) -> Index {
    let mut b = Builder::new();
    let label = any(t, &["C:", "D:", r"\\server\share", r"C:\data\Ärger", r"\"]);
    let _ = b.add(5, 5, 5, F_DIR, 0, 0, label.as_bytes());
    for i in 0..rows {
        // Files as parents too, which are to be refused.
        let up = if i > 0 && !t.flip(4) { 20 + t.pick(i as usize) as u32 } else { 5 };
        let r = odd_row(t, 20 + i, up);
        let _ = b.add(r.rec, r.seq, r.parent, r.flags, r.size, r.mtime, &r.name);
    }
    b.finish()
}

fn odd_changes(t: &mut Tape, rows: u32) -> Vec<u8> {
    let mut out = Vec::new();
    for _ in 0..1 + t.pick(12) {
        let rec = 20 + t.pick(rows as usize + 9) as u32;
        let kind = t.pick(6).min(2) as u8;
        out.push(kind);
        out.extend(rec.to_le_bytes());
        match kind {
            0 => {}
            1 => out.extend((1 + t.pick(3) as u16).to_le_bytes()),
            _ => {
                let links = if t.flip(8) { t.pick(4) } else { 1 };
                out.push(links as u8);
                for _ in 0..links {
                    let up = if t.flip(4) { 5 } else { 20 + t.pick(rows as usize + 9) as u32 };
                    let r = odd_row(t, rec, up);
                    out.extend([&r.seq.to_le_bytes()[..], &r.parent.to_le_bytes(), &[r.flags], &r.size.to_le_bytes()].concat());
                    out.extend([&r.mtime.to_le_bytes()[..], &block(&r.name)].concat());
                }
            }
        }
    }
    out
}

/// A value that some words take.
fn value(t: &mut Tape) -> String {
    let number = |t: &mut Tape| {
        let n = [t.pick(4), t.pick(300), t.pick(100_000)][t.pick(3)];
        format!("{n}{}{}", any(t, &["", "", "", ".5"]), any(t, &["", "", "kb", "MB", "gb", "tb", "b", "k"]))
    };
    match t.pick(9) {
        0 => number(t),
        1 => format!("{}{}", any(t, &[">", ">=", "<", "<=", "="]), number(t)),
        2 => format!("{}..{}", number(t), number(t)),
        3 => any(t, &["today", "yesterday", "2020", "2021-03", "2020-02-29", "2019..2021", ">2020-06", "<=2022", "2024-01-01..", "..2021"])
            .into(),
        4 => any(t, &["zip", "pdf;txt", "tar.gz", "JPG;mp3", "", ";", "empty", "tiny", "huge", "D", "H!S", "d!h"]).into(),
        5 => any(t, &["thisweek", "lastmonth", "last7days", "today..", "2021..2020", "2021-13", "1601", "99999", "1969", "2106-02-08"])
            .into(),
        _ => String::from_utf8_lossy(&odd_name(t)).into_owned(),
    }
}

const WORDS: [&str; 60] = [
    "ext:",
    "size:",
    "dm:",
    "path:",
    "folder:",
    "file:",
    "exact:",
    "regex:",
    "case:",
    "startwith:",
    "endwith:",
    "ww:",
    "wholeword:",
    "wfn:",
    "root:",
    "empty:",
    "infolder:",
    "parent:",
    "parents:",
    "len:",
    "attrib:",
    "filelist:",
    "filelistfilename:",
    "count:",
    "content:",
    "utf8content:",
    "utf16content:",
    "utf16becontent:",
    "ansicontent:",
    "dc:",
    "da:",
    "dupe:",
    "sizedupe:",
    "dmdupe:",
    "namepartdupe:",
    "attribdupe:",
    "runcount:",
    "audio:",
    "video:",
    "doc:",
    "pic:",
    "zip:",
    "exe:",
    "image:",
    "lt:",
    "&lt:",
    "#65:",
    "&#x416:",
    "sp:",
    "&quot:",
    "vert:",
    "datemodified:",
    "type:",
    "name:",
    "nosuch:",
    "EXT:",
    "Size:",
    "attributes:",
    "child:",
    "c:",
];

/// A word with a value that it takes.
fn fitting(t: &mut Tape) -> String {
    let op = any(t, &["", ">", ">=", "<", "<=", "="]);
    let small = t.pick(30);
    match t.pick(8) {
        0 => format!("size:{op}{}{}", small * 37, any(t, &["", "kb", "mb", "gb", "b"])),
        1 => format!("size:{small}..{}{}", small * 99, any(t, &["", "kb", "mb"])),
        2 => format!("{}{op}{}", any(t, &["dm:", "dc:", "da:"]), any(t, &["2020", "2021-03", "2020-02-29", "today", "yesterday", "2018"])),
        3 => format!("{}{op}{}", any(t, &["len:", "parents:", "runcount:"]), small),
        4 => format!("attrib:{}", any(t, &["h", "D", "s", "!h", "d!h", "h!s", "l"])),
        5 => format!("ext:{}", any(t, &["txt", "zip;pdf", "gz;tar.gz", "mp3;jpg;docx", "TXT"])),
        6 => {
            any(t, &["folder:", "file:", "root:", "empty:", "audio:", "doc:", "pic:", "zip:", "count:5", "size:tiny", "size:empty"]).into()
        }
        _ => {
            format!("{}{}", any(t, &["path:", "case:", "ww:", "startwith:", "endwith:", "infolder:", "parent:", "exact:"]), any(t, &PIECES))
        }
    }
}

fn term(t: &mut Tape, ix: &Index) -> String {
    let text = match t.pick(8) {
        0..=2 => any(t, &PIECES).to_owned(),
        // A piece of a real path or name.
        3 | 4 => {
            let path: Vec<char> = ix.path(t.pick(ix.len())).chars().collect();
            let from = t.pick(path.len());
            let to = from + 1 + t.pick((path.len() - from).min(12));
            path[from..to].iter().collect()
        }
        5 => format!("*{}", any(t, &PIECES)),
        6 => format!("{}?{}*", any(t, &PIECES), any(t, &PIECES)),
        _ => String::from_utf8_lossy(&odd_name(t)).into_owned(),
    };
    let text = if t.flip(4) { format!("\"{text}\"") } else { text };
    match t.pick(10) {
        0..=3 => text,
        4 => format!("{}{}", any(t, &WORDS), value(t)),
        5 | 6 => fitting(t),
        7 => any(t, &WORDS).into(),
        _ => format!("{}{text}", any(t, &WORDS)),
    }
}

fn search(t: &mut Tape, ix: &Index) -> String {
    let mut out = String::new();
    let wild = t.flip(5);
    for i in 0..1 + t.pick(4) {
        if i > 0 {
            out += any(t, &[" ", " ", " ", " | ", "|", "  "]);
        }
        out += any(t, if wild { &["", "", "!", "!!", "<", "<<", "!<"] } else { &["", "", "", "", "!"] });
        out += &term(t, ix);
        out += any(t, if wild { &["", "", "", ">", ">>", " <x>"] } else { &["", "", " <e | r>"] });
    }
    if t.pick(4) > 0 {
        // Closed as it should be.
        let open = out.matches('<').count().saturating_sub(out.matches('>').count());
        out += &">".repeat(open);
    }
    out
}

/// Patterns that both libraries take, or should refuse.
const PATTERNS: [&str; 40] = [
    "^a",
    "a$",
    r"\.txt$",
    "^(report|main)",
    "[a-f]+",
    "[^a-z]",
    "x1|ab",
    "a.b",
    "a*b+",
    "(ab){2}",
    "a{1,3}",
    r"\d",
    r"\d{4}",
    r"\w+\.\w+",
    r"\bmain\b",
    r"\s",
    r"\S+$",
    "é",
    "Ä",
    "[а-я]+",
    "ДАННЫЕ",
    "^.$",
    "^..$",
    "^.{3}$",
    "(?:a|b)c",
    "(?i)REPORT",
    "(?-i)Report",
    "ß",
    "[",
    "(",
    "*a",
    "a**",
    r"\",
    "a{2",
    "(?P<n>a)",
    "(?<n>a)",
    r"(a)\1",
    "(?=a)",
    r"\x41",
    ".*",
];

fn mutated(t: &mut Tape, good: &[u8]) -> Vec<u8> {
    let mut b = good.to_vec();
    for _ in 0..t.pick(5) {
        if b.is_empty() {
            break;
        }
        let i = t.pick(b.len());
        match t.pick(6) {
            0 => b.truncate(i),
            1 => {
                b.remove(i);
            }
            2 => {
                let to = (i + 1 + t.pick(20)).min(b.len());
                let copy = b[i..to].to_vec();
                b.splice(i..i, copy);
            }
            3 => b[i] = [0, 1, 0x7F, 0xFF][t.pick(4)],
            _ => b[i] = t.byte(),
        }
    }
    b
}

/// What happened since the last time, and what is there now.
fn batch(d: &mut Disk) -> Vec<u8> {
    let mut b = (d.events.len() as u32).to_le_bytes().to_vec();
    for e in std::mem::take(&mut d.events) {
        b.extend([&e.kind.to_le_bytes()[..], &block(e.path)].concat());
    }
    for p in d.paths() {
        b.extend([&[u8::from(d.at[&p])][..], &block(&p)].concat());
    }
    b
}

fn follow_disk(t: &mut Tape, q: &mut Questions) {
    let mut d = Disk::default();
    q.ask(b'I', save(&table(&[(5, 5, F_DIR, 0, 0, "X:")])));
    for _ in 0..200 {
        d.step(t);
        if t.flip(12) {
            q.ask(b'D', batch(&mut d));
        }
    }
}

#[test]
#[ignore = "writes a file for experiments/parity/run.ps1"]
fn write_questions() {
    let path = std::env::var("SEEKLING_QUESTIONS").expect("SEEKLING_QUESTIONS names the file to write");
    let q = &mut Questions(BufWriter::new(File::create(path).unwrap()));
    // Another seed asks other questions.
    let t = &mut Tape(mix64(std::env::var("SEEKLING_SEED").map_or(2026, |v| v.parse().unwrap())));

    // Every character there is, alone and between others.
    let all: Vec<char> = ('\0'..=char::MAX).collect();
    for part in all.chunks(64) {
        q.ask(b'F', part.iter().collect::<String>());
        q.ask(b'F', part.iter().flat_map(|&c| ['A', c, 'Σ']).collect::<String>());
    }
    for _ in 0..2000 {
        q.ask(b'F', (0..t.pick(12)).map(|_| t.byte()).collect::<Vec<u8>>());
        q.ask(b'F', odd_name(t));
    }

    // Small indexes with odd names, changed again and again.
    for _ in 0..150 {
        let rows = 1 + t.pick(200) as u32;
        let ix = odd_index(t, rows);
        let file = save(&ix);
        q.ask(b'I', &file);
        for _ in 0..200 {
            q.ask(b'Q', search(t, &ix));
        }
        for _ in 0..6 {
            q.ask(b'Q', format!("regex:\"{}\"", any(t, &PATTERNS)));
            q.ask(b'H', format!("{}\u{1}{}", ix.path(t.pick(ix.len())), any(t, &PIECES)));
            let lines = [
                format!("{}\t{}", t.pick(9), ix.path(t.pick(ix.len()))),
                any(t, &["exact", ""]).into(),
                ix.path(t.pick(ix.len())),
                format!("{}:={}", any(t, &["Work", "size", "a b", "x"]), term(t, &ix)),
                format!("work: {} x:", term(t, &ix)),
                format!("{{\"tag_name\":\"v{}.{}.{}\"}}", t.pick(2), t.pick(5), t.pick(12)),
            ];
            q.ask(b'L', lines.join("\u{1}"));
            q.ask(b'C', odd_changes(t, rows));
            q.ask(b'Q', search(t, &ix));
        }
        q.ask(b'I', mutated(t, &file));
    }

    // Spaces beyond ASCII around a value belong to it.
    for text in ["size:>1\u{a0}", "len:\u{3000}5", "count:3\u{a0}", "attrib:d\u{2003}", "dm:2020\u{a0}", "runcount:\u{a0}"] {
        q.ask(b'Q', text);
    }
    q.ask(b'L', "\u{a0}work\u{a0}:=\u{a0}a\u{a0}\u{1}work: x");

    // A large one, for the ways that only many rows take.
    q.ask(b'S', 300_000u64.to_le_bytes());
    let big = bench::synthetic(3000);
    for text in bench::QUERIES {
        q.ask(b'Q', text);
    }
    for _ in 0..400 {
        q.ask(b'Q', search(t, &big));
    }
    for _ in 0..20 {
        q.ask(b'C', odd_changes(t, 300_000));
        q.ask(b'Q', search(t, &big));
    }

    // Documents, lists and what NTFS hands out, whole and damaged.
    let pdfs = crate::pdf::tests::samples();
    let zips = super::document::samples();
    let lists = super::filelist::samples();
    let xml = [
        "<w:p><w:r><w:t>Hel</w:t></w:r><w:r><w:t>lo you</w:t></w:r></w:p><w:p>next</w:p>",
        "a &amp;&lt;b&gt; &#1055;&#x44F; &#x1F600;&#160;x&nbsp;y <!-- no --> <![CDATA[1 < 2]]>",
        "<style>p {}</style>t<script a='b'>if (a<b) {}</script>u\r\n  <row><c r=\"A1\" t=\"s\"><v>17</v></c><c><v>42</v></c></row>",
    ];
    for i in 0..6000 {
        // The first time as they are.
        let mut some = |of: &[Vec<u8>]| of.get(i).cloned().unwrap_or_else(|| mutated(t, &of[i % of.len()]));
        let (pdf, zip, list) = (some(&pdfs), some(&zips), some(&lists));
        q.ask(b'P', pdf);
        q.ask(b'Z', zip);
        q.ask(b'E', list);
        q.ask(b'X', mutated(t, xml[i % 3].as_bytes()));
        let journal = super::ntfs::journal_sample();
        q.ask(b'J', mutated(t, &journal));
        let records: Vec<u8> = super::ntfs::record_samples()
            .iter()
            .flat_map(|(rec, r)| [rec.to_le_bytes().to_vec(), block(if i > 0 && t.flip(3) { mutated(t, r) } else { r.clone() })].concat())
            .collect();
        q.ask(b'M', records);
        q.ask(b'R', (0..t.pick(40)).map(|_| if t.flip(3) { t.byte() } else { 0x11 * t.pick(3) as u8 }).collect::<Vec<u8>>());
        q.ask(b'V', (0..t.pick(200)).map(|_| if t.flip(3) { t.byte() } else { t.pick(20) as u8 }).collect::<Vec<u8>>());
    }

    // A long batch in which a folder takes the place of a file. The Blood version leaves the file in the index.
    let mut d = Disk::default();
    q.ask(b'I', save(&table(&[(5, 5, F_DIR, 0, 0, "X:"), (20, 5, F_DIR, 0, 0, "a"), (21, 5, 0, 0, 0, "src")])));
    d.at.extend([("a".into(), true), ("src".into(), false)]);
    d.delete("src");
    d.shift("a", "src");
    for i in 0..40 {
        d.add(&format!("f{i}"), false);
        d.delete(&format!("f{i}"));
    }
    q.ask(b'D', batch(&mut d));

    // Files and folders that come, go and move.
    for _ in 0..400 {
        follow_disk(t, q);
    }
    q.0.flush().unwrap();
}
