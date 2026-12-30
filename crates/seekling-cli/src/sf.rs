//! What `sf` can do.

use rayon::prelude::*;
use seekling_engine::bench::{bench_ms, bench_start, bench_update};
use seekling_engine::*;
use seekling_native as native;
use std::fs::{self, File};
use std::io::{self, ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const HELP: &str = "\
sf: search file names

  sf volumes                      list local volumes
  sf index C: [FILE]              index a volume and save it (default: sf.sfidx)
  sf search [--network] FILE QUERY...
                                  search a saved index
  sf sync FILE                    bring a saved index up to date and save it
  sf watch FILE [SECONDS]         print the live count as files change
  sf bench ROWS                   time a made-up index of this many rows

content:, dc: and da: ask the disk about each file the index names. Files on network drives
and servers are left out unless --network is given, because an index made by somebody else
could name any server, and Windows would sign in there as you. content: reads at most
100,000 files.
";

/// Why a command ended early.
pub enum Stop {
    File(String, io::Error),
    Index(BadFile),
    Query(BadQuery),
    Other(String),
    /// Nobody reads what is written, as with `sf search ... | more` that was left.
    Output,
}

impl From<BadFile> for Stop {
    fn from(e: BadFile) -> Stop {
        Stop::Index(e)
    }
}
impl From<BadQuery> for Stop {
    fn from(e: BadQuery) -> Stop {
        Stop::Query(e)
    }
}
/// Only writing the output fails without a file name.
impl From<io::Error> for Stop {
    fn from(_: io::Error) -> Stop {
        Stop::Output
    }
}

fn ms(since: Instant) -> String {
    bench_ms(since.elapsed()) + " ms"
}

/// Runs one command and returns the exit code: 1 when something can't be done, 2 when it was asked for in a wrong way, and 3 when
/// an index is too old to be brought up to date.
pub fn run(args: &[String], out: &mut dyn Write, err: &mut dyn Write) -> u8 {
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let done = match args[..] {
        ["volumes", ..] => volumes(out),
        ["index", label, ref rest @ ..] => index(label, rest.first().unwrap_or(&"sf.sfidx"), out),
        // Only before the file name, so that it can still be searched for.
        ["search", "--network", file, ref query @ ..] if !query.is_empty() => search(file, query, true, out, err),
        ["search", file, ref query @ ..] if file != "--network" && !query.is_empty() => search(file, query, false, out, err),
        ["sync", file, ..] => follow(file, None, out),
        ["watch", file, ref rest @ ..] => follow(file, Some(rest.first().and_then(|n| n.parse().ok()).unwrap_or(10)), out),
        // The made-up index numbers its rows in 32 bits, and more would not fit in an index anyway.
        ["bench", rows, ..] => bench(rows.parse().unwrap_or(100_000).min(100_000_000), out),
        _ => out.write_all(HELP.as_bytes()).map_err(Stop::from).map(|()| if matches!(args[..], [] | ["help", ..]) { 0 } else { 2 }),
    };
    let (text, code) = match done {
        Ok(code) => return code,
        Err(Stop::File(path, e)) => (format!("{path}: {}", reason(&e)), 1),
        Err(Stop::Index(e)) => (format!("bad index file: {e}"), 1),
        Err(Stop::Query(e)) => (format!("bad query at {}: {e}", e.at), 2),
        Err(Stop::Other(why)) => (why, 1),
        Err(Stop::Output) => return 1,
    };
    let _ = writeln!(err, "{text}");
    code
}

/// The same words whatever language Windows speaks, for what happens most.
fn reason(e: &io::Error) -> String {
    match e.kind() {
        ErrorKind::NotFound => "No such file or directory".into(),
        ErrorKind::PermissionDenied => "Permission denied".into(),
        _ => e.to_string(),
    }
}

fn volumes(out: &mut dyn Write) -> Result<u8, Stop> {
    for v in native::volumes() {
        writeln!(out, "{} {} serial={}{}", v.label, v.fs, v.serial, if v.live { "" } else { " no journal" })?;
    }
    Ok(0)
}

fn index(label: &str, to: &str, out: &mut dyn Write) -> Result<u8, Stop> {
    let Some(v) = native::volume(label) else {
        writeln!(out, "{label} is not a local volume")?;
        return Ok(1);
    };
    let t = Instant::now();
    let (ix, denied, how) = match native::build_from_mft(&v) {
        Ok(ix) => (ix, 0, "the MFT"),
        Err(_) => {
            let (ix, denied) = native::build(&v, &AtomicBool::new(false));
            (ix, denied, "a folder scan")
        }
    };
    writeln!(out, "{} files indexed from {how} in {}; {denied} folders refused", ix.live(), ms(t))?;
    let t = Instant::now();
    let file = save(&ix);
    write_whole(to, &file)?;
    writeln!(out, "saved {} bytes in {}", file.len(), ms(t))?;
    Ok(0)
}

fn load_from(path: &str, out: &mut dyn Write) -> Result<Index, Stop> {
    let t = Instant::now();
    let ix = load(&fs::read(path).map_err(|e| Stop::File(path.into(), e))?)?;
    writeln!(out, "{} files loaded in {}", ix.live(), ms(t))?;
    Ok(ix)
}

/// Writes a file under another name first, so that nobody finds half of it and the old one stays if this fails.
pub fn write_whole(path: &str, data: &[u8]) -> Result<(), Stop> {
    let mut part = PathBuf::from(path).into_os_string();
    part.push(format!(".{}.tmp", std::process::id()));
    let part = Path::new(&part);
    let write = || {
        let mut f = File::create_new(part)?;
        let done = f.write_all(data).and_then(|()| f.sync_all());
        drop(f);
        done.and_then(|()| fs::rename(part, path)).inspect_err(|_| {
            let _ = fs::remove_file(part);
        })
    };
    write().map_err(|e| Stop::File(path.into(), e))
}

fn search(file: &str, query: &[&str], network: bool, out: &mut dyn Write, err: &mut dyn Write) -> Result<u8, Stop> {
    let ix = load_from(file, out)?;
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |t| t.as_secs() as i64);
    let q = native::parse("", &query.join(" "), now)?;
    if asks_runs(&q) {
        let _ = writeln!(err, "runcount: works only in the window, which counts what is opened there");
        return Ok(2);
    }
    let t = Instant::now();
    let stamp = AtomicU64::new(1);
    let bits = find_bits(&ix, &q, &stamp, 1);
    let mut rows = pick(&bits, &ix, count_bits(&bits), &stamp, 1);
    if q.dupe != 0 {
        rows = ix.dupes(&rows, q.dupe);
    }
    if !q.late.is_empty() {
        let Some(kept) = ask_disk(&ix, &q, &rows, network, err) else { return Ok(2) };
        rows = if q.dupe != 0 { ix.dupes(&kept, q.dupe) } else { kept };
    }
    if q.limit > 0 {
        rows.truncate(q.limit as usize);
    }
    let took = ms(t);
    let mut text = String::new();
    for &r in rows.iter().take(50) {
        text += &ix.path(r as usize);
        text.push('\n');
    }
    writeln!(out, "{text}{} matches in {took}", rows.len())?;
    Ok(0)
}

/// Keeps the files that pass what only the disk knows. Nothing when that would read too many.
fn ask_disk(ix: &Index, q: &Query, rows: &[u32], network: bool, err: &mut dyn Write) -> Option<Vec<u32>> {
    let probe = native::Probe::new(q);
    let far = native::far_letters();
    let path_of = |&r: &u32| {
        let mut path = Vec::new();
        ix.path_into(r as usize, &mut path);
        native::may_ask(&path, far, network).then_some((r, path))
    };
    let asked: Vec<(u32, Vec<u8>)> = rows.iter().filter_map(path_of).collect();
    let left = rows.len() - asked.len();
    if left > 0 {
        let more = if network { "" } else { " --network asks network drives and servers too." };
        let _ = writeln!(err, "{left} files were left out: they are on a network drive or a server, or have no full path.{more}");
    }
    if probe.reads && asked.len() > native::MAX_READ {
        let (n, max) = (asked.len(), native::MAX_READ);
        let _ = writeln!(err, "content: would read {n} files. Narrow it down to {max}, for example with ext: or path:");
        return None;
    }
    let stamp = AtomicU64::new(1);
    // One big file must not keep others waiting behind it.
    Some(asked.par_iter().with_max_len(4).filter(|(_, path)| probe.passes(path, &stamp, 1)).map(|(r, _)| *r).collect())
}

/// Brings an index up to date once, or for some seconds, and saves it.
fn follow(file: &str, seconds: Option<u64>, out: &mut dyn Write) -> Result<u8, Stop> {
    let mut ix = load_from(file, out)?;
    // Without a root there is no drive letter to open the journal of.
    if ix.root() == NONE {
        writeln!(out, "this index is empty: index the volume again")?;
        return Ok(1);
    }
    let Some(h) = native::open_journal(&String::from_utf8_lossy(ix.name(ix.root() as usize))) else {
        writeln!(out, "this volume has no change journal")?;
        return Ok(1);
    };
    // Four rounds a second, and no more seconds than can be counted in rounds.
    for _ in 0..seconds.map_or(1, |s| s.saturating_mul(4)) {
        let t = Instant::now();
        let was = ix.next_usn;
        if !native::catch_up(&mut ix, &h) {
            writeln!(out, "the journal no longer covers this index: index the volume again")?;
            return Ok(3);
        }
        if ix.next_usn != was {
            writeln!(out, "{} files, {} rows, up to date in {}", ix.live(), ix.len(), ms(t))?;
        }
        if seconds.is_some() {
            std::thread::sleep(Duration::from_millis(250));
        }
    }
    write_whole(file, &save(&ix))?;
    Ok(0)
}

/// Prints one `name value unit` line for each result, which `scripts/benchmark.ps1` reads.
fn bench(rows: u64, out: &mut dyn Write) -> Result<u8, Stop> {
    let (mut ix, mut put) = bench_start(rows).map_err(|e| Stop::Other(e.to_string()))?;
    // While the index is still in use below.
    let (working, private) = native::memory();
    put += &format!("working_set {} KB\nprivate {} KB\n", working / 1024, private / 1024);
    bench_update(&mut ix, &mut put);
    out.write_all(put.as_bytes())?;
    Ok(0)
}
