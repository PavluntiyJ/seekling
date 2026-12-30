//! These tests change real files, but only inside a temporary folder of their own. Each has the name of the test in `src/native`
//! that it was ported from.

mod files;
mod probe;
mod rules;
mod watch;

use crate::scan::*;
use crate::win32::*;
use crate::*;
use seekling_engine as engine;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::Relaxed};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

static GO: AtomicBool = AtomicBool::new(false);

/// A folder that goes with all that is in it.
struct TempDir(PathBuf);

impl TempDir {
    fn new() -> TempDir {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let name = format!("seekling-test-{}-{}", std::process::id(), NEXT.fetch_add(1, Relaxed));
        // Short names such as `RUNNER~1` would be other names than those the disk has.
        let dir = fs::canonicalize(std::env::temp_dir()).unwrap().join(name);
        fs::create_dir(&dir).unwrap();
        TempDir(dir)
    }

    /// Its path without `\\?\`.
    fn path(&self) -> &str {
        self.0.to_str().unwrap().trim_start_matches(r"\\?\")
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let gone = fs::remove_dir_all(&self.0);
        if !std::thread::panicking() {
            gone.unwrap();
        }
    }
}

fn label(path: &str) -> &str {
    &path[..2]
}

fn cmd(args: &[&str]) {
    let done = Command::new("cmd").args(args).output().unwrap();
    assert!(done.status.success(), "{args:?}: {}", String::from_utf8_lossy(&done.stderr));
}

fn pause(ms: u64) {
    std::thread::sleep(Duration::from_millis(ms));
}

/// Tries for some seconds.
fn soon(mut done: impl FnMut() -> bool) -> bool {
    (0..150).any(|n| {
        if n > 0 {
            pause(30);
        }
        done()
    })
}

/// Numbers that only look random.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let a = (self.0 ^ (self.0 >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        let b = (a ^ (a >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        b ^ (b >> 31)
    }
    fn pick(&mut self, n: usize) -> usize {
        (self.next() >> 8) as usize % n
    }
}

/// Runs a test with several seeds at once. `SEEKLING_RUNS` says how many, and `SEEKLING_SEED` names a single one. These change
/// real files, so there are few.
fn seeds(run: impl Fn(u64) + Sync) {
    let number = |name| std::env::var(name).ok().and_then(|s: String| s.parse::<u64>().ok());
    if let Some(seed) = number("SEEKLING_SEED") {
        return run(seed);
    }
    let all: Vec<u64> = (0..number("SEEKLING_RUNS").unwrap_or(6).min(40)).collect();
    for some in all.chunks(8) {
        std::thread::scope(|s| {
            for &seed in some {
                let run = &run;
                std::thread::Builder::new().name(format!("seed {seed}")).spawn_scoped(s, move || run(seed)).unwrap();
            }
        });
    }
}

/// Makes, renames, moves or deletes something in the folder.
fn stir(r: &mut Rng, step: u64, dirs: &mut Vec<String>, files: &mut Vec<String>) {
    let up = dirs[r.pick(dirs.len())].clone();
    match r.pick(7) {
        0 | 1 => {
            let p = format!(r"{up}\file é{step}.txt");
            fs::write(&p, step.to_string()).unwrap();
            files.push(p);
        }
        2 => {
            let p = format!(r"{up}\dir 日本{step}");
            fs::create_dir(&p).unwrap();
            dirs.push(p);
        }
        3 if !files.is_empty() => {
            let p = format!(r"{up}\link{step}");
            fs::hard_link(&files[r.pick(files.len())], &p).unwrap();
            files.push(p);
        }
        4 if !files.is_empty() => fs::remove_file(files.swap_remove(r.pick(files.len()))).unwrap(),
        5 if dirs.len() > 1 => {
            // Move a folder, with everything in it, to a folder outside it.
            let was = dirs[1 + r.pick(dirs.len() - 1)].clone();
            let inside = format!(r"{was}\");
            if up != was && !up.starts_with(&inside) {
                let now = format!(r"{up}\moved{step}");
                rename(&was, &now);
                for p in dirs.iter_mut().chain(files) {
                    if *p == was || p.starts_with(&inside) {
                        p.replace_range(..was.len(), &now);
                    }
                }
            }
        }
        6 if dirs.len() > 3 => {
            let was = dirs[1 + r.pick(dirs.len() - 1)].clone();
            fs::remove_dir_all(&was).unwrap();
            let inside = format!(r"{was}\");
            dirs.retain(|d| *d != was && !d.starts_with(&inside));
            files.retain(|f| !f.starts_with(&inside));
        }
        _ => {}
    }
}

/// A virus scanner that still reads a file in a folder keeps the folder from being renamed for a moment.
fn rename(was: impl AsRef<Path>, now: impl AsRef<Path>) {
    assert!(soon(|| fs::rename(&was, &now).is_ok()));
}

fn list_of(path: &str, follow: bool, real: bool) -> Found {
    list(&Dir { path: path.into(), rec: engine::ROOT_REC, follow }, real, &mut Box::new(Block::new()))
}

fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs() as i64
}
