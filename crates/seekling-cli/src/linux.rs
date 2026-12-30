//! What `sf` can do on Linux.

use seekling_engine::bench::{bench_ms, bench_start, bench_text, bench_update};
use seekling_engine::{BadFile, BadQuery, asks_runs, load, save, tame};
use seekling_linux as native;
use std::ffi::{OsStr, OsString};
use std::fs;
use std::io::{self, Write};
use std::os::unix::ffi::OsStrExt;
use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::time::Instant;

const HELP: &str = "\
sf: search file names

  sf volumes                      list mounted file systems, and which of them a scan enters
  sf index FOLDER [FILE]          index a folder, or / for the computer, and save it (default: sf.sfidx)
  sf search FILE QUERY...         search a saved index
  sf serve [FILE]                 answer searches over a pipe, for the window
  sf bench ROWS                   time a made-up index of this many rows
  sf bench-text                   time XML extraction and content scanning

A saved index does not follow changes: index the folder again. It holds the names of your files,
so only you can read it. runcount: works only in the window.
";

/// How many results are printed.
const SHOWN: usize = 50;

/// Why a command ended early.
enum Stop {
    File(OsString, io::Error),
    Index(BadFile),
    Query(BadQuery),
    Other(String),
    /// Nobody reads what is written, as with `sf search ... | head -1`.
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

/// Runs one command and returns the exit code: 1 when something can't be done, and 2 when it was asked for in a wrong way.
pub fn run(args: &[OsString], out: &mut (impl Write + Send), err: &mut dyn Write) -> u8 {
    let args: Vec<&OsStr> = args.iter().map(OsString::as_os_str).collect();
    let verb = args.first().map_or(Some(""), |a| a.to_str());
    let done = match (verb, args.get(1..).unwrap_or_default()) {
        (Some("volumes"), []) => volumes(out),
        (Some("index"), [folder]) => index(folder, OsStr::new("sf.sfidx"), out),
        (Some("index"), [folder, file]) => index(folder, file, out),
        (Some("search"), [file, query @ ..]) if !query.is_empty() => search(file, query, out, err),
        (Some("serve"), rest @ ([] | [_])) => serve(rest.first().copied(), out),
        // The made-up index numbers its rows in 32 bits, and more would not fit in an index anyway.
        (Some("bench"), [rows]) => bench(rows.to_str().and_then(|n| n.parse().ok()).unwrap_or(100_000).min(100_000_000), out),
        (Some("bench-text"), []) => out.write_all(bench_text().as_bytes()).map_err(Stop::from).map(|()| 0),
        _ => out.write_all(HELP.as_bytes()).map_err(Stop::from).map(|()| if matches!(verb, Some("" | "help")) { 0 } else { 2 }),
    };
    let (text, code) = match done {
        Ok(code) => return code,
        Err(Stop::File(path, e)) => (format!("{}: {e}", path.display()), 1),
        Err(Stop::Index(e)) => (format!("bad index file: {e}"), 1),
        Err(Stop::Query(e)) => (format!("bad query at {}: {e}", e.at), 2),
        Err(Stop::Other(why)) => (why, 1),
        Err(Stop::Output) => return 1,
    };
    let _ = writeln!(err, "{text}");
    code
}

fn failed(path: &OsStr) -> impl FnOnce(io::Error) -> Stop {
    |e| Stop::File(path.into(), e)
}

fn volumes(out: &mut dyn Write) -> Result<u8, Stop> {
    for m in native::mounts().map_err(|e| Stop::Other(e.to_string()))? {
        out.write_all(&m.at)?;
        writeln!(out, " {}{}", m.fs, if m.local() { "" } else { " left out" })?;
    }
    Ok(0)
}

fn index(folder: &OsStr, to: &OsStr, out: &mut dyn Write) -> Result<u8, Stop> {
    let t = Instant::now();
    let real = native::real_path(folder.as_bytes()).map_err(failed(folder))?;
    let mounted = native::mounts().map_err(|e| Stop::Other(e.to_string()))?;
    let w = native::scan(&[real], &native::Rules::once(&mounted), &AtomicBool::new(false));
    let ix = w.all.finish();
    writeln!(out, "{} files indexed in {}; {} folders refused", ix.live(), ms(t), w.denied)?;
    let t = Instant::now();
    let file = save(&ix);
    native::write_whole(Path::new(to), &file).map_err(failed(to))?;
    writeln!(out, "saved {} bytes in {}", file.len(), ms(t))?;
    Ok(0)
}

fn search(file: &OsStr, query: &[&OsStr], out: &mut dyn Write, err: &mut dyn Write) -> Result<u8, Stop> {
    let t = Instant::now();
    let ix = load(&fs::read(file).map_err(failed(file))?)?;
    writeln!(out, "{} files loaded in {}", ix.live(), ms(t))?;
    let words: Vec<_> = query.iter().map(|w| w.to_string_lossy()).collect();
    let q = native::parse("", &words.join(" "))?;
    if asks_runs(&q) {
        let _ = writeln!(err, "runcount: works only in the window");
        return Ok(2);
    }
    let t = Instant::now();
    let (rows, more) = native::find(&ix, &q);
    let took = ms(t);
    let mut text = Vec::new();
    for &r in rows.iter().take(SHOWN) {
        text.append(&mut tame(&native::path_of(&ix, r as usize)));
        text.push(b'\n');
    }
    out.write_all(&text)?;
    writeln!(out, "{} matches in {took}", rows.len())?;
    if more {
        writeln!(out, "only the first {} files were read", native::MAX_READ)?;
    }
    Ok(0)
}

fn serve(cache: Option<&OsStr>, out: &mut (impl Write + Send)) -> Result<u8, Stop> {
    let cache = cache.filter(|c| !c.is_empty()).map(Path::new);
    native::serve(cache, io::stdin(), out).map_err(|e| Stop::Other(format!("sf: {e}")))?;
    Ok(0)
}

/// Prints one `name value unit` line for each result.
fn bench(rows: u64, out: &mut dyn Write) -> Result<u8, Stop> {
    let (mut ix, mut put) = bench_start(rows).map_err(|e| Stop::Other(e.to_string()))?;
    // While the index is still in use below.
    put += &format!("rss {} KB\n", rss_kb());
    bench_update(&mut ix, &mut put);
    out.write_all(put.as_bytes())?;
    Ok(0)
}

fn rss_kb() -> u64 {
    let text = fs::read_to_string("/proc/self/status").unwrap_or_default();
    let line = text.lines().find_map(|l| l.strip_prefix("VmRSS:"));
    line.and_then(|l| l.split_whitespace().next()?.parse().ok()).unwrap_or(0)
}
