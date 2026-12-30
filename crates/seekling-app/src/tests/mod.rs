//! The tests of the window's program, but not of the window itself: `scripts\ui.ps1` and `actions.ps1` drive that.

mod indexer;
mod names;
mod search;
mod settings;
mod window;

use crate::shared::{Ask, Db, Found, Mail, Shared, Vol};
use crate::win::Hwnd;
use seekling_engine::{Builder, F_DIR, Index};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

/// A folder of its own for one test, which goes with everything in it.
struct Temp(PathBuf);

impl Temp {
    fn new() -> Temp {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let name = format!("seekling-app-test-{}-{}", std::process::id(), NEXT.fetch_add(1, Relaxed));
        let dir = std::env::temp_dir().join(name);
        std::fs::create_dir(&dir).unwrap();
        // The temporary folder can have a short name, as on GitHub, and Windows reports changes with long ones.
        Temp(dir.canonicalize().unwrap())
    }
    fn path(&self) -> String {
        self.0.to_str().unwrap().trim_start_matches(r"\\?\").to_owned()
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn strings(all: &[&str]) -> Vec<String> {
    all.iter().map(|&s| s.to_owned()).collect()
}

/// Numbers that look like chance.
fn mix(n: u64) -> u64 {
    let mut z = n.wrapping_add(0x9E37_79B9_7F4A_7C15);
    z = (z ^ z >> 30).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ z >> 27).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ z >> 31
}

fn vol(label: &str, ix: Index) -> Vol {
    Vol { label: label.to_owned(), serial: 1, ix, slow: false, cut: vec![], source: String::new() }
}

/// A drive with `n` files, some with a capital, and with sizes and dates that repeat.
fn volume(label: &str, seed: u64, n: u32) -> Vol {
    let mut b = Builder::new();
    assert!(b.add(5, 5, 5, F_DIR, 0, 0, label.as_bytes()));
    let mut r = seed;
    for i in 0..n {
        r = mix(r.wrapping_add(i.into()));
        let name = format!("{}{}", if r % 2 == 0 { "File" } else { "file" }, r % 1000);
        assert!(b.add(100 + i, 1, 5, 0, r % 50, 1000 + (r % 97) as u32, name.as_bytes()));
    }
    Vol { serial: seed, ..vol(label, b.finish()) }
}

/// What the threads share, without a window. Its newest search is number 1.
fn shared_in(dir: &str, vols: Vec<Vol>) -> Shared {
    let s = Shared::new(Db::new(vols), Mail::default(), Hwnd::default(), dir).unwrap();
    s.stamp.store(1, Relaxed);
    s
}
fn shared(vols: Vec<Vol>) -> Shared {
    shared_in("", vols)
}

fn asking(text: &str) -> Ask {
    Ask { text: text.to_owned(), mine: 1, ..Ask::default() }
}

/// The names of the results, one after the other.
fn names_of(s: &Shared, f: &Found) -> String {
    let d = s.db();
    let name = |i: usize| d.row(f, i).map(|(v, r)| String::from_utf8_lossy(v.ix.name(r)).into_owned()).unwrap();
    (0..f.rows.len()).map(name).collect::<Vec<_>>().join(" ")
}

fn found(s: &Shared, text: &str) -> String {
    crate::search::search(s, &asking(text), true).map_or("none".to_owned(), |f| names_of(s, &f))
}
