//! Synthetic benchmarks over a made-up index and text scanning. The same row count always gives the same index.

use crate::content::{Encoding, Needle};
use crate::digest::mix64;
use crate::document::plain_text;
use crate::file::{load, save};
use crate::index::*;
use crate::query::{Now, parse};
use crate::search::*;
use std::error::Error;
use std::hint::black_box;
use std::io::Write;
use std::sync::atomic::AtomicU64;
use std::time::{Duration, Instant};

const WORDS: [&str; 24] = [
    "report",
    "image",
    "index",
    "node",
    "module",
    "test",
    "Microsoft",
    "cache",
    "config",
    "data",
    "main",
    "setup",
    "Update",
    "service",
    "backup",
    "photo",
    "invoice",
    "project",
    "library",
    "kernel",
    "shader",
    "texture",
    "log",
    "readme",
];
const EXTS: [&str; 16] =
    [".dll", ".js", ".txt", ".png", ".json", ".exe", ".h", ".cpp", ".md", ".zip", ".pdf", ".xml", ".ts", ".tmp", ".log", ".jpg"];

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        mix64(self.0)
    }
}

/// One folder for every eight rows, nested at random; names average about 20 bytes, and one in 16 has letters outside ASCII.
pub fn synthetic(rows: u64) -> Index {
    let mut r = Rng(42);
    let mut b = Builder::new();
    let _ = b.add(5, 5, 5, F_DIR, 0, 0, b"X:");
    let mut name = Vec::new();
    for i in 1..rows {
        let x = r.next();
        let dir = i % 8 == 1;
        let up = if i < 9 { 5 } else { 100 + (r.next() % (i / 8) * 8) as u32 + 1 };
        let word = |k: u64| WORDS[(k % 24) as usize].as_bytes();
        name.clear();
        name.extend_from_slice(word(x));
        if x >> 60 > 3 {
            name.push(b'_');
            name.extend_from_slice(word(x >> 8));
        }
        if (x >> 56) & 15 == 0 {
            name.extend_from_slice("Übersicht_ДАННЫЕ".as_bytes());
        }
        let _ = write!(name, "-{}", (x >> 20) % 1_000_000);
        if !dir {
            name.extend_from_slice(EXTS[(x >> 40) as usize % 16].as_bytes());
        }
        let size = if dir { 0 } else { r.next() >> (24 + (x >> 50) % 36) };
        let _ = b.add(100 + i as u32, 1, up, if dir { F_DIR } else { 0 }, size, 1_500_000_000 + ((x >> 12) % 200_000_000) as u32, &name);
    }
    b.finish()
}

pub fn bench_ms(t: Duration) -> String {
    let ns = t.as_nanos();
    format!("{}.{:02}", ns / 1_000_000, ns / 10_000 % 100)
}

pub const QUERIES: [&str; 20] = [
    "e",
    "re",
    "report",
    "report_backup",
    "kernel-9999",
    "zzzzqq",
    "ext:exe",
    "ext:png;jpg;pdf",
    "*.zip",
    "report !ext:tmp",
    "folder:project",
    "size:>1gb",
    "path:shader",
    r"regex:^main.*7\.md",
    "dm:2020",
    "invoice | photo ext:pdf",
    r"path:project\report",
    "exact:main-7.md",
    "данные",
    "<image | texture> !<ext:png | size:<1kb>",
];

/// Runs `f` and puts how long it took on a line of `put`.
fn timed<T>(put: &mut String, what: &str, f: impl FnOnce() -> T) -> T {
    let t = Instant::now();
    let out = black_box(f());
    *put += &format!("{what} {} ms\n", bench_ms(t.elapsed()));
    out
}

/// Runs the index benchmarks and returns the live index together with the lines collected so far. Callers measure process memory
/// before calling `bench_update`, so the index is still alive.
pub fn bench_start(rows: u64) -> Result<(Index, String), Box<dyn Error>> {
    let mut put = String::new();
    let ix = timed(&mut put, "build", || synthetic(rows));
    let file = timed(&mut put, "save", || save(&ix));
    put += &format!("file {} KB\n", file.len() / 1024);
    let again = timed(&mut put, "load", || load(&file))?;
    put += &format!("columns {} KB\n", again.bytes() / 1024);
    let stamp = AtomicU64::new(1);
    let now = Now { unix: 1_766_750_400, offset: 0 };
    let mut all = Vec::new();
    for text in QUERIES {
        let q = parse(text, now)?;
        let mut one = Vec::new();
        let mut hits = 0;
        for _ in 0..25 {
            let t = Instant::now();
            let bits = find_bits(&ix, &q, &stamp, 1);
            hits = count_bits(&bits);
            let got = pick(&bits, &ix, hits, &stamp, 1);
            one.push(t.elapsed());
            black_box(got.len());
        }
        all.extend_from_slice(&one);
        one.sort_unstable();
        put += &format!("query[{}] {} ms hits={hits} max={}\n", text.replace(' ', "+"), bench_ms(one[12]), bench_ms(one[24]));
    }
    all.sort_unstable();
    put += &format!("search_p50 {} ms\nsearch_p95 {} ms\n", bench_ms(all[all.len() / 2]), bench_ms(all[all.len() * 95 / 100]));
    timed(&mut put, "sort_size", || order_by(&ix, &ix.order, SortBy::Size).len());
    timed(&mut put, "sort_path", || order_by(&ix, &ix.order, SortBy::Path).len());
    Ok((ix, put))
}

/// Times renaming 1,000 folders in `ix` and appends the line to `put`.
pub fn bench_update(ix: &mut Index, put: &mut String) {
    let moved = |i: u32| Row { rec: 100 + i * 8 + 1, seq: 1, parent: 5, flags: F_DIR, size: 0, mtime: 0, name: format!("moved{i}").into() };
    let batch: Vec<Change> = (0..1000).map(|i| Change::Set(vec![moved(i)])).collect();
    timed(put, "update_1000_dirs", || ix.apply(&batch).len());
}

/// The middle time of `n` runs.
fn middle(n: usize, mut run: impl FnMut() -> Duration) -> String {
    let mut times: Vec<Duration> = (0..n).map(|_| run()).collect();
    times.sort_unstable();
    bench_ms(times[n / 2])
}

/// Micro-benchmarks for XML extraction (`plain_text`) and content scanning (`Needle::found`).
pub fn bench_text() -> String {
    // A realistic Office XML document of about 4 MB, with tags, attributes, namespaces and entities.
    let xml = concat!(
        r#"<w:p w:rsidR="00A1B2C3"><w:r><w:t xml:space="preserve">Quarterly &amp; annual report &lt;2026&gt; for project alpha "#,
        r#"&quot;seekling&quot; &#8212; section </w:t></w:r><w:r><w:tab/><w:t>12345</w:t></w:r></w:p>"#,
        "\n"
    );
    let xml = xml.repeat(20_000).into_bytes();
    let mut len = 0;
    let time = middle(15, || {
        let copy = xml.clone();
        let t = Instant::now();
        let plain = plain_text(copy);
        let took = t.elapsed();
        len = black_box(plain.len());
        took
    });
    let mut put = format!("xml_plain_4mb {time} ms out={len}\n");

    // About 16 MB of plain text without what is looked for.
    let line = b"The quick brown fox jumps over the lazy dog 0123456789 alpha beta gamma delta epsilon zeta.\n";
    let hay = line.repeat(16_000_000usize.div_ceil(line.len()));
    let cases = [
        ("needle_auto_16mb", Needle::new(b"seekling_target")),
        ("needle_short_16mb", Needle::new(b"xyz")),
        ("needle_utf8_16mb", Needle::for_encoding(b"seekling_target", Encoding::Utf8)),
        ("needle_cyr_16mb", Needle::new("данные_отчет".as_bytes())),
    ];
    for (name, needle) in cases {
        let mut hit = false;
        let time = middle(11, || {
            let t = Instant::now();
            hit = black_box(needle.found(&hay));
            t.elapsed()
        });
        put += &format!("{name} {time} ms hit={hit}\n");
    }
    put
}
