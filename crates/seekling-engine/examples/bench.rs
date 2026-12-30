//! `sf bench ROWS` for the Rust engine: the same measurements in the same order, with one `name value unit` on each line.

use seekling_engine::bench::{bench_start, bench_text, bench_update};
use std::error::Error;
use std::process::Command;

/// The working set and the private memory of this program in KB, as the system tells anybody who asks. Asking for it in the
/// program itself would take `unsafe`.
fn memory() -> Option<(u64, u64)> {
    if cfg!(windows) {
        let ask = format!("$p = Get-Process -Id {}; \"$($p.WorkingSet64) $($p.PrivateMemorySize64)\"", std::process::id());
        let out = Command::new("powershell").args(["-NoProfile", "-Command", &ask]).output().ok()?;
        let text = String::from_utf8(out.stdout).ok()?;
        let (working, private) = text.trim().split_once(' ')?;
        Some((working.parse::<u64>().ok()? / 1024, private.parse::<u64>().ok()? / 1024))
    } else {
        let text = std::fs::read_to_string("/proc/self/status").ok()?;
        let field = |name: &str| text.lines().find_map(|l| l.strip_prefix(name)?.split_whitespace().next()?.parse().ok());
        Some((field("VmRSS:")?, field("RssAnon:")?))
    }
}

fn main() -> Result<(), Box<dyn Error>> {
    let what = std::env::args().nth(1).unwrap_or("100000".into());
    if what == "text" {
        print!("{}", bench_text());
        return Ok(());
    }
    let (mut ix, mut put) = bench_start(what.parse()?)?;
    // While the index is still in use below.
    if let Some((working, private)) = memory() {
        put += &format!("working_set {working} KB\nprivate {private} KB\n");
    }
    bench_update(&mut ix, &mut put);
    print!("{put}");
    Ok(())
}
