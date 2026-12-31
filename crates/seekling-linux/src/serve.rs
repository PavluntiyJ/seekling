//! `sf serve`: an index that stays in memory and follows the disk, for a window that talks to it through a pipe.
//!
//! Both sides send lines of fields with tabs between them. In a field `\t`, `\n` and `\\` stand for a tab, a new line and a
//! backslash; everything else is as it is, so a name need not be text.
//!
//! ```text
//! roots  PATH...                     index these folders from now on
//! scan                               scan them again
//! own    NAME QUERY...               the user's own filters from now on, in pairs
//! opened PATH...                     count that these were opened
//! moved  FROM TO                     a file or folder was renamed, so its count goes along
//! forget                             forget all counts
//! find   ID SORT DESC FILTER QUERY   both have to match; SORT is name, path, size, date or runs, and DESC 0 or 1
//! rows   ID FROM COUNT               the results of that search from there on
//!
//! state  WORD FILES DENIED UNWATCHED scanning, or ready
//! changed                            the results may be others now
//! found  ID COUNT MICROSECONDS MORE  MORE is 1 if there were too many files to read
//! bad    ID WHY                      the query can't be understood
//! row    ID PLACE SIZE TIME FLAGS OPENED PATH
//! filter ID NAME QUERY               this was no search but a filter to keep, or to forget without a QUERY
//! end    ID                          no more rows for that request; there are none if the index changed since
//! ```

use crate::find::AT_ONCE;
use crate::follow::{Eye, allowance, read_again, rest, worn};
use crate::kernel::{Bell, Notify, wait};
use crate::mounts::mounts;
use crate::probe::{Probe, candidates};
use crate::scan::{Rules, path_of};
use crate::time::{parse, turned};
use crate::whole::write_whole;
use seekling_engine::*;
use std::fs;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::Instant;

/// What was asked last.
#[derive(Clone, Debug)]
struct Wish {
    id: u64,
    by_runs: bool,
    by: SortBy,
    desc: bool,
    filter: String,
    text: String,
}

#[derive(Debug)]
struct Desk {
    ix: Index,
    /// Goes up with every change of the index, after which rows have other numbers.
    version: u64,
    /// Goes up with every new scan, after which records have other numbers too.
    scans: u64,
    wish: Option<Wish>,
    /// The results shown now, of which search, and of which state of the index.
    rows: Vec<u32>,
    shown: u64,
    shown_version: u64,
    roots: Vec<Vec<u8>>,
    own: Vec<(String, String)>,
    runs: Runs,
    again: bool,
    quit: bool,
}

/// What the threads share.
struct Server<W> {
    desk: Mutex<Desk>,
    /// Where answers go, until nobody is there to read them.
    out: Mutex<Option<W>>,
    /// The number of the newest search.
    stamp: AtomicU64,
    /// Ends the scan that is running.
    stop: AtomicBool,
    finder: Bell,
    indexer: Bell,
    /// Where the index and the counts of opened files are kept, if anywhere.
    cache: Option<PathBuf>,
    counts: Option<PathBuf>,
}

/// The most rows that one request gives.
const MAX_ROWS: usize = 10_000;
/// The longest line that is taken in.
const MAX_LINE: u64 = 16_777_216;

pub(crate) fn escape(field: &[u8], out: &mut Vec<u8>) {
    for &c in field {
        match c {
            b'\t' => out.extend_from_slice(b"\\t"),
            b'\n' => out.extend_from_slice(b"\\n"),
            b'\\' => out.extend_from_slice(b"\\\\"),
            _ => out.push(c),
        }
    }
}

/// The fields of a line.
pub(crate) fn fields(line: &[u8]) -> Vec<Vec<u8>> {
    let field = |raw: &[u8]| {
        let mut f = Vec::with_capacity(raw.len());
        let mut rest = raw.iter().copied();
        while let Some(c) = rest.next() {
            f.push(match c {
                b'\\' => match rest.next() {
                    Some(b't') => b'\t',
                    Some(b'n') => b'\n',
                    Some(e) => e,
                    None => c,
                },
                _ => c,
            });
        }
        f
    };
    line.split(|&c| c == b'\t').map(field).collect()
}

fn text_of(f: &[u8]) -> String {
    String::from_utf8_lossy(f).into_owned()
}
fn number_of(f: &[u8]) -> u64 {
    std::str::from_utf8(f).ok().and_then(|t| t.parse().ok()).unwrap_or(0)
}

/// The rows that these records have now, without those that are gone.
pub(crate) fn rows_now(ix: &Index, recs: &[u32]) -> Vec<u32> {
    recs.iter().filter_map(|&rec| ix.find(rec)).collect()
}

/// The path as the index has it, which is how it is counted. Nothing for one that can't be told from another in a file of lines.
pub(crate) fn countable(path: &[u8]) -> Option<String> {
    if path.first() != Some(&b'/') || path.iter().any(|c| matches!(c, b'\\' | b'\n' | b'\r')) {
        return None;
    }
    String::from_utf8(turned(path)).ok()
}

/// Ends the program if its thread panics. The others would wait for it for ever, while the window starts a new `sf` once this
/// one is gone.
struct Fuse;

impl Drop for Fuse {
    fn drop(&mut self) {
        if thread::panicking() {
            std::process::exit(101);
        }
    }
}

impl<W: Write + Send> Server<W> {
    fn desk(&self) -> MutexGuard<'_, Desk> {
        self.desk.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Writes whole lines, so that two threads don't mix theirs.
    fn tell(&self, lines: &[u8]) {
        let mut out = self.out.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(w) = &mut *out
            && w.write_all(lines).and_then(|()| w.flush()).is_err()
        {
            // If nobody listens any more, the input ends too.
            *out = None;
        }
    }

    fn wanted(&self, mine: u64) -> bool {
        self.stamp.load(Relaxed) == mine
    }

    /// Those of `recs` that pass. The disk is slow, so it is asked without the lock. Nothing if a newer search has started, or a
    /// new scan gave the records other numbers.
    fn ask_disk(&self, recs: &[u32], scans: u64, p: &Probe, mine: u64) -> Option<Vec<u32>> {
        let mut out = Vec::new();
        for recs in recs.chunks(AT_ONCE) {
            let part: Vec<(u32, Vec<u8>)> = {
                let d = self.desk();
                if d.scans != scans || !self.wanted(mine) {
                    return None;
                }
                recs.iter().filter_map(|&rec| Some((rec, path_of(&d.ix, d.ix.find(rec)? as usize)))).collect()
            };
            out.append(&mut p.passing(&part, &self.stamp, mine));
        }
        Some(out)
    }

    /// Has a search made again that a change of the index overtook. The window doesn't ask again by itself for one that it takes for one
    /// that asks the disk.
    fn again(&self, w: &Wish) {
        let mut d = self.desk();
        if d.wish.is_none() && self.wanted(w.id) {
            d.wish = Some(w.clone());
        }
    }

    /// Answers one search. Nothing if a newer one has started, or if it has to be made again.
    fn answer(&self, w: &Wish) -> Option<Vec<u8>> {
        let t = Instant::now();
        let id = w.id;
        if let Some((name, query)) = definition(&w.text) {
            let mut line = format!("filter\t{id}\t{name}\t").into_bytes();
            escape(query.as_bytes(), &mut line);
            line.push(b'\n');
            return Some(line);
        }
        let text = expand(&w.text, &self.desk().own);
        let mut query = match parse(&w.filter, &text) {
            Ok(q) => q,
            Err(e) => return Some(format!("bad\t{id}\t{}\n", e.why).into_bytes()),
        };
        let late = !query.late.is_empty();
        let mut more = false;
        let (mut rows, version, scans);
        {
            let d = self.desk();
            (version, scans) = (d.version, d.scans);
            if w.by_runs || asks_runs(&query) {
                query.counted = d.runs.rows(&d.ix);
            }
            let bits = find_bits(&d.ix, &query, &self.stamp, id);
            rows = pick(&bits, &d.ix, count_bits(&bits), &self.stamp, id);
            if late {
                (rows, more) = candidates(&d.ix, rows, &query);
                // Files change while the disk is asked. Records stay the same then, and rows don't.
                for r in &mut rows {
                    *r = d.ix.rec[*r as usize];
                }
            }
        }
        if late {
            let Some(kept) = self.ask_disk(&rows, scans, &Probe::new(&query), id) else {
                self.again(w);
                return None;
            };
            rows = kept;
        }
        let count = {
            let d = &mut *self.desk();
            if !self.wanted(id) {
                return None;
            }
            // A new scan gave the records other numbers, or the index moved on and with it the rows.
            let overtaken = if late { d.scans != scans } else { d.version != version };
            if overtaken {
                None
            } else {
                if late {
                    rows = rows_now(&d.ix, &rows);
                    if d.version != version && w.by_runs {
                        query.counted = d.runs.rows(&d.ix);
                    }
                }
                if query.dupe != 0 {
                    rows = d.ix.dupes(&rows, query.dupe);
                }
                if w.by_runs {
                    rows = by_runs(rows, &query.counted, w.desc);
                } else {
                    if w.by != SortBy::Name {
                        rows = order_by(&d.ix, &rows, w.by);
                    }
                    if w.desc {
                        rows.reverse();
                    }
                }
                if query.limit > 0 {
                    rows.truncate(query.limit as usize);
                }
                (d.shown, d.shown_version, d.rows) = (id, d.version, rows);
                Some(d.rows.len())
            }
        };
        let Some(count) = count else {
            self.again(w);
            return None;
        };
        Some(format!("found\t{id}\t{count}\t{}\t{}\n", t.elapsed().as_micros(), u8::from(more)).into_bytes())
    }

    fn searching(&self) {
        loop {
            let (wish, quit) = {
                let mut d = self.desk();
                (d.wish.take(), d.quit)
            };
            if quit {
                return;
            }
            let Some(w) = wish else {
                wait(&self.finder, None, -1);
                continue;
            };
            if let Some(line) = self.answer(&w) {
                self.tell(&line);
            }
        }
    }

    /// The rows from `from` on, as lines.
    fn page(&self, id: u64, from: u64, count: u64) -> Vec<u8> {
        let mut out = Vec::new();
        let d = self.desk();
        if d.shown == id && d.shown_version == d.version {
            let count = count.min(MAX_ROWS as u64) as usize;
            for (i, &r) in d.rows.iter().enumerate().skip(usize::try_from(from).unwrap_or(usize::MAX)).take(count) {
                let r = r as usize;
                let opened = if d.runs.is_empty() { 0 } else { d.runs.of(&d.ix.path(r)) };
                let (size, time, flags) = (d.ix.size[r], d.ix.mtime[r], d.ix.flags[r]);
                out.extend_from_slice(format!("row\t{id}\t{i}\t{size}\t{time}\t{flags}\t{opened}\t").as_bytes());
                escape(&path_of(&d.ix, r), &mut out);
                out.push(b'\n');
            }
        }
        out.extend_from_slice(format!("end\t{id}\n").as_bytes());
        out
    }

    /// Keeps the index current until the program ends.
    fn indexing(&self) {
        let mut eye = Eye::none();
        let mut rules = Rules::once(&[]);
        let mut roots = Vec::new();
        let mut refused = 0;
        // When missed changes may cause the next scan.
        let mut ready = Instant::now();
        let told = |files: usize, refused: u64, eye: &Eye| {
            self.tell(format!("state\tready\t{files}\t{refused}\t{}\nchanged\n", eye.unwatched()).as_bytes());
        };
        loop {
            let scan_now = {
                let mut d = self.desk();
                if d.quit {
                    return;
                }
                let go = std::mem::take(&mut d.again);
                if go {
                    roots.clone_from(&d.roots);
                    self.stop.store(false, Relaxed);
                }
                go
            };
            let began = Instant::now();
            if eye.lost && !scan_now && began < ready {
                wait(&self.indexer, None, (ready - began).as_millis() as i32 + 1);
                continue;
            }
            if scan_now || eye.lost {
                self.tell(b"state\tscanning\t0\t0\t0\n");
                rules = Rules::new(&mounts().unwrap_or_default(), Notify::new().ok().map(Arc::new), allowance());
                let (ix, denied) = eye.look(&roots, &rules, &self.stop);
                refused = denied;
                ready = Instant::now() + rest(began.elapsed());
                // Other folders were chosen meanwhile.
                if self.stop.load(Relaxed) {
                    continue;
                }
                let file = self.cache.as_ref().map(|path| (path, save(&ix)));
                let files = ix.live();
                {
                    let mut d = self.desk();
                    d.ix = ix;
                    d.version += 1;
                    d.scans += 1;
                }
                told(files, refused, &eye);
                // Without it the next start only takes longer.
                if let Some((path, file)) = file
                    && let Err(e) = write_whole(path, &file)
                {
                    eprintln!("the index was not saved: {e}");
                }
                continue;
            }
            if !eye.catch() {
                wait(&self.indexer, eye.notify.as_deref(), -1);
                continue;
            }
            if eye.lost {
                continue;
            }
            // What belongs together often comes in a burst.
            wait(&self.indexer, None, 100);
            eye.catch();
            // Only this thread changes the index, so it is the same one each time.
            let mut again = eye.plan(&self.desk().ix);
            read_again(&mut again, &rules, &self.stop);
            let mut news = eye.compare(&self.desk().ix, again);
            eye.fill(&mut news, &rules, &self.stop);
            // A listing that was cut short looks like an empty folder, and everything is scanned again anyway.
            if self.stop.load(Relaxed) || news.changes.is_empty() {
                continue;
            }
            let (files, old) = {
                let mut d = self.desk();
                d.ix.apply(&news.changes);
                d.version += 1;
                eye.tidy(&d.ix);
                (d.ix.live(), worn(&d.ix).then(|| d.ix.clone()))
            };
            // Made without the lock. Only this thread changes the index, so nothing is missed.
            if let Some(old) = old {
                let fresh = old.compact();
                let mut d = self.desk();
                d.ix = fresh;
                d.version += 1;
            }
            told(files, refused, &eye);
        }
    }

    /// Does what one of the lines about counts asks for, and keeps the counts in their file.
    fn count(&self, f: &[Vec<u8>]) {
        let text = {
            let mut d = self.desk();
            match (&f[0][..], &f[1..]) {
                (b"forget", _) => d.runs.clear(),
                (b"opened", paths) => paths.iter().filter_map(|p| countable(p)).for_each(|p| d.runs.add(&p)),
                (_, [from, to]) => {
                    if let (Some(from), Some(to)) = (countable(from), countable(to)) {
                        d.runs.moved(&from, &to);
                    }
                }
                _ => {}
            }
            std::mem::take(&mut d.runs.news).then(|| d.runs.text())
        };
        if let (Some(text), Some(file)) = (text, &self.counts)
            && let Err(e) = write_whole(file, text.as_bytes())
        {
            eprintln!("the counts were not saved: {e}");
        }
    }

    /// Does what one line asks for.
    fn obey(&self, line: &[u8]) {
        let f = fields(line);
        match (&f[0][..], &f[1..]) {
            (verb @ (b"roots" | b"scan"), paths) => {
                {
                    let mut d = self.desk();
                    if verb == b"roots" {
                        d.roots = paths.iter().filter(|p| p.starts_with(b"/")).cloned().collect();
                    }
                    d.again = true;
                    self.stop.store(true, Relaxed);
                }
                self.indexer.ring();
            }
            (b"opened" | b"moved" | b"forget", _) => {
                self.count(&f);
                self.tell(b"changed\n");
            }
            (b"own", pairs) => {
                let mut d = self.desk();
                d.own.clear();
                for [name, query] in pairs.as_chunks().0 {
                    set_own(&mut d.own, &text_of(name), &text_of(query));
                }
            }
            (b"find", [id, sort, desc, filter, text]) => {
                let by = match &sort[..] {
                    b"path" => SortBy::Path,
                    b"size" => SortBy::Size,
                    b"date" => SortBy::Date,
                    _ => SortBy::Name,
                };
                let (id, by_runs, desc) = (number_of(id), sort == b"runs", desc == b"1");
                self.stamp.store(id, Relaxed);
                self.desk().wish = Some(Wish { id, by_runs, by, desc, filter: text_of(filter), text: text_of(text) });
                self.finder.ring();
            }
            (b"rows", [id, from, count]) => {
                let lines = self.page(number_of(id), number_of(from), number_of(count));
                self.tell(&lines);
            }
            _ => {}
        }
    }
}

/// More than the counts ever take.
const MAX_COUNTS: u64 = 1 << 28;

/// The counts, from a file of its own and not from a link or a pipe that somebody put in its place.
pub(crate) fn read_counts(path: &Path) -> io::Result<String> {
    let f = fs::OpenOptions::new().read(true).custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK).open(path)?;
    if !f.metadata()?.is_file() {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let mut text = String::new();
    f.take(MAX_COUNTS).read_to_string(&mut text)?;
    Ok(text)
}

/// Serves until `input` ends. `cache` is a file to start with and to save the index in, if any. The counts of opened files are in
/// `runs.txt` beside it.
pub fn serve(cache: Option<&Path>, input: impl Read, out: impl Write + Send) -> io::Result<()> {
    let old = cache.and_then(|path| load(&fs::read(path).ok()?).ok());
    let counts = cache.map(|path| path.with_file_name("runs.txt"));
    let runs = counts.as_ref().and_then(|file| read_counts(file).ok()).unwrap_or_default();
    let desk = Desk {
        ix: old.unwrap_or_default(),
        version: 0,
        scans: 0,
        wish: None,
        rows: vec![],
        shown: 0,
        shown_version: 0,
        roots: vec![],
        own: vec![],
        runs: Runs::parse(&runs, true),
        again: false,
        quit: false,
    };
    let s = Server {
        desk: Mutex::new(desk),
        out: Mutex::new(Some(out)),
        stamp: AtomicU64::new(0),
        stop: AtomicBool::new(false),
        finder: Bell::new()?,
        indexer: Bell::new()?,
        cache: cache.map(PathBuf::from),
        counts,
    };
    thread::scope(|threads| {
        threads.spawn(|| {
            let _fuse = Fuse;
            s.searching();
        });
        threads.spawn(|| {
            let _fuse = Fuse;
            s.indexing();
        });
        let _fuse = Fuse;
        let mut input = BufReader::new(input);
        let mut line = Vec::new();
        // A line without an end was cut off, or is too long.
        while input.by_ref().take(MAX_LINE).read_until(b'\n', &mut line).is_ok() && line.pop() == Some(b'\n') {
            s.obey(&line);
            line.clear();
        }
        {
            let mut d = s.desk();
            d.quit = true;
            s.stop.store(true, Relaxed);
        }
        s.stamp.store(u64::MAX, Relaxed);
        s.finder.ring();
        s.indexer.ring();
    });
    Ok(())
}
