//! The tests that need files make them in a temporary folder of their own.

mod files;
mod follow;
mod rules;
mod serve;

use crate::mounts::Mount;
use crate::scan::{Rules, path_of, scan};
use crate::{find, parse};
use seekling_engine::Index;
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};

pub struct TempDir(PathBuf);

impl TempDir {
    pub fn new() -> TempDir {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        // Without links on the way, since the index has the real path.
        let base = fs::canonicalize(std::env::temp_dir()).unwrap();
        let dir = base.join(format!("seekling-test-{}-{}", std::process::id(), NEXT.fetch_add(1, Relaxed)));
        fs::create_dir(&dir).unwrap();
        TempDir(dir)
    }
    pub fn top(&self) -> &str {
        self.0.to_str().unwrap()
    }
    pub fn at(&self, name: &str) -> String {
        format!("{}/{name}", self.top())
    }
    pub fn dir(&self, name: &str) {
        fs::create_dir(self.at(name)).unwrap();
    }
    pub fn put(&self, name: &str, what: impl AsRef<[u8]>) {
        fs::write(self.at(name), what).unwrap();
    }
    pub fn rename(&self, from: &str, to: &str) {
        fs::rename(self.at(from), self.at(to)).unwrap();
    }
    pub fn remove(&self, name: &str) {
        fs::remove_dir_all(self.at(name)).unwrap();
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// An index of `top` alone.
pub fn index(top: &str, mounted: &[Mount]) -> Index {
    let w = scan(&[top.into()], &Rules::once(mounted), &AtomicBool::new(false));
    assert_eq!(w.denied, 0);
    w.all.finish()
}

/// What a search finds below `top`: the paths from there on, sorted.
pub fn found(ix: &Index, top: &str, text: &str) -> String {
    let rows = find(ix, &parse("", text).unwrap()).0;
    let paths = rows.iter().map(|&r| String::from_utf8_lossy(&path_of(ix, r as usize)).into_owned());
    let mut below: Vec<String> = paths.filter_map(|p| Some(p.strip_prefix(top)?.strip_prefix('/')?.to_owned())).collect();
    below.sort();
    below.join(" ")
}
