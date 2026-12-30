//! The tests that need more than one module. Each has the name of the test in `src/engine` that it was ported from.

mod audit;
mod content;
mod corpus;
mod document;
mod engine;
mod filelist;
mod follow;
mod highlight;
mod ntfs;
mod opened;
mod own;
mod query_ext;
mod questions;
mod release;
mod runs;
mod search_fast;
mod shortcuts;

use crate::digest::mix64;
use crate::*;
use std::sync::atomic::AtomicU64;

const T0: Now = Now { unix: 1_766_750_400, offset: 0 };
const ZERO: Now = Now { unix: 0, offset: 0 };

fn row(rec: u32, parent: u32, name: &str, dir: bool, size: u64) -> Row {
    Row { rec, seq: 1, parent, flags: if dir { F_DIR } else { 0 }, size, mtime: 1000 + rec, name: name.into() }
}

fn build(rows: &[Row]) -> Index {
    let mut b = Builder::new();
    for r in rows {
        assert!(b.add(r.rec, r.seq, r.parent, r.flags, r.size, r.mtime, &r.name));
    }
    b.finish()
}

/// Rows given as record, parent, flags, size, time and name.
fn table(rows: &[(u32, u32, u8, u64, u32, &str)]) -> Index {
    let mut b = Builder::new();
    for &(rec, parent, flags, size, mtime, name) in rows {
        assert!(b.add(rec, 1, parent, flags, size, mtime, name.as_bytes()));
    }
    b.finish()
}

fn sample() -> Index {
    build(&[
        row(5, 5, "C:", true, 0),
        row(40, 30, "Report.PDF", false, 2_000_000),
        row(30, 5, "Projects", true, 0),
        row(31, 30, "src", true, 0),
        row(41, 31, "main.blood", false, 500),
        row(42, 31, "Straße Übung.txt", false, 10),
        row(43, 5, "backup.zip", false, 3_000_000_000),
        row(44, 30, "report.pdf", false, 7),
        row(45, 31, "a report (1).tmp", false, 9),
    ])
}

fn set(r: Row) -> Change {
    Change::Set(vec![r])
}

/// The row of `rec`, which is there.
fn at(ix: &Index, rec: u32) -> usize {
    ix.find(rec).expect("the record is there") as usize
}

/// The path of a record, or "none".
fn one(ix: &Index, rec: u32) -> String {
    ix.find(rec).map_or("none".into(), |i| ix.path(i as usize))
}

fn bits(ix: &Index, q: &Query) -> Vec<u64> {
    find_bits(ix, q, &AtomicU64::new(1), 1)
}

fn has(bits: &[u64], i: usize) -> bool {
    is_hidden(bits, i)
}

/// How many rows a search finds.
fn hits(ix: &Index, text: &str) -> usize {
    count_bits(&bits(ix, &parse(text, T0).unwrap_or_else(|e| panic!("{text}: {e}"))))
}

fn picked(ix: &Index, q: &Query) -> Vec<String> {
    let found = bits(ix, q);
    let rows = pick(&found, ix, count_bits(&found), &AtomicU64::new(1), 1);
    rows.iter().map(|&r| String::from_utf8_lossy(ix.name(r as usize)).into_owned()).collect()
}

/// The names that a search finds.
fn names(ix: &Index, text: &str) -> String {
    picked(ix, &parse(text, T0).unwrap_or_else(|e| panic!("{text}: {e}"))).join(",")
}

/// What is wrong with a search.
fn why(text: &str) -> String {
    parse(text, T0).map_or_else(|e| e.why, |_| "accepted".into())
}

/// Numbers that look random. The same seed gives the same ones.
struct Tape(u64);

impl Tape {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(1);
        mix64(self.0)
    }
    /// A number below `n`.
    fn pick(&mut self, n: usize) -> usize {
        ((u128::from(self.next()) * n as u128) >> 64) as usize
    }
    fn flip(&mut self, one_in: usize) -> bool {
        self.pick(one_in) == 0
    }
    fn byte(&mut self) -> u8 {
        self.pick(256) as u8
    }
}

/// Runs a test with many different tapes, and says which one failed. `SEEKLING_SEED` runs only one, and `SEEKLING_RUNS` sets how
/// many there are.
fn many(test: impl Fn(u64, &mut Tape)) {
    struct Say(u64);
    impl Drop for Say {
        fn drop(&mut self) {
            if std::thread::panicking() {
                eprintln!("failed with SEEKLING_SEED={}", self.0);
            }
        }
    }
    let number = |name: &str| std::env::var(name).ok().map(|v| v.parse::<u64>().expect("a number"));
    let seeds = match number("SEEKLING_SEED") {
        Some(seed) => seed..seed + 1,
        None => 0..number("SEEKLING_RUNS").unwrap_or(256),
    };
    for seed in seeds {
        let _say = Say(seed);
        test(seed, &mut Tape(mix64(seed + 1)));
    }
}

fn random_name(t: &mut Tape) -> String {
    const PARTS: [&str; 10] = ["a", "B", "report", "Ä", ".txt", "x1", "_", "ab", "Zz", "é"];
    (0..1 + t.pick(4)).map(|_| PARTS[t.pick(10)]).collect()
}
