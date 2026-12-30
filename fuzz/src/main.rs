//! The targets without cargo-fuzz, which doesn't run on Windows: damages the samples in `corpus` for some seconds each. It
//! doesn't learn which damage reaches new code, so it finds less.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::time::{Duration, Instant};

struct Rng(u64);

impl Rng {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as usize % n.max(1)
    }
}

fn damage(b: &mut Vec<u8>, other: &[u8], r: &mut Rng) {
    for _ in 0..=r.below(6) {
        let at = r.below(b.len());
        let end = b.len().min(at + 1 + r.below(16));
        match r.below(8) {
            _ if b.is_empty() => b.extend(other),
            0 => b[at] ^= 1 << r.below(8),
            1 => b[at] = [0, 1, 0x7F, 0x80, 0xFF][r.below(5)],
            2 => b[at..end].fill([0, 0xFF][r.below(2)]),
            3 => b.truncate(at),
            4 => drop(b.drain(at..end)),
            5 => b.extend_from_within(at..end),
            6 => b[at] = b[at].wrapping_add(r.below(9) as u8).wrapping_sub(4),
            _ => {
                let from = r.below(other.len());
                b.splice(at..end, other[from..other.len().min(from + 1 + r.below(64))].iter().copied());
            }
        }
    }
}

fn main() {
    // Without it the engine keeps panics to itself, and every target would seem to be fine.
    if !cfg!(fuzzing) {
        eprintln!("Build it with RUSTFLAGS='--cfg fuzzing', as README.md says.");
        std::process::exit(2);
    }
    let mut args = std::env::args().skip(1);
    let seconds = args.next().map_or(10, |s| s.parse().expect("how many seconds"));
    let seed: u64 = args.next().map_or(1, |s| s.parse().expect("a number to start from"));
    let only = args.next();
    if let Some(only) = &only {
        assert!(seekling_fuzz::TARGETS.iter().any(|t| t.0 == only), "there is no target {only}");
    }
    let corpus = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("corpus");
    let mut failed = false;
    for (name, run) in seekling_fuzz::TARGETS {
        if only.as_ref().is_some_and(|only| only != name) {
            continue;
        }
        let files = std::fs::read_dir(corpus.join(name)).expect("the samples; README.md says how to make them");
        let mut samples: Vec<_> = files.map(|f| std::fs::read(f.unwrap().path()).unwrap()).collect();
        assert!(!samples.is_empty(), "no samples for {name}; README.md says how to make them");
        samples.sort();
        let mut r = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
        let (start, mut runs, mut slowest) = (Instant::now(), 0u64, Duration::ZERO);
        while start.elapsed() < Duration::from_secs(seconds) {
            let mut b = samples[r.below(samples.len())].clone();
            let other = r.below(samples.len());
            damage(&mut b, &samples[other], &mut r);
            let t = Instant::now();
            if catch_unwind(AssertUnwindSafe(|| run(&b))).is_err() {
                let dir = corpus.with_file_name("artifacts").join(name);
                std::fs::create_dir_all(&dir).unwrap();
                std::fs::write(dir.join(format!("panic-{seed}-{runs}")), &b).unwrap();
                failed = true;
                break;
            }
            slowest = slowest.max(t.elapsed());
            runs += 1;
        }
        println!("{name}: {runs} runs from {} samples, the slowest took {slowest:?}", samples.len());
    }
    std::process::exit(i32::from(failed));
}
