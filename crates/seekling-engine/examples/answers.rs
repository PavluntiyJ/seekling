//! Prints what the engine answers to the questions in a file, one line for each. `experiments/parity/main.blood` is the same
//! program in Blood, and `experiments/parity/run.ps1` compares what the two say.
//!
//! A question is a letter, a length in four bytes and that many bytes. Some set the index that the ones after them are about.
//! The match in `main` says what each letter stands for. All numbers have the low byte first.

use seekling_engine::*;
use std::collections::HashMap;
use std::fmt::Write;
use std::sync::atomic::AtomicU64;

const T0: Now = Now { unix: 1_766_750_400, offset: 3600 };

/// Reads a question from its start to its end. The file is our own, so it is not checked.
struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    fn more(&self) -> bool {
        !self.0.is_empty()
    }
    fn take(&mut self, n: usize) -> &'a [u8] {
        let (head, rest) = self.0.split_at(n);
        self.0 = rest;
        head
    }
    fn int(&mut self, bytes: usize) -> u64 {
        self.take(bytes).iter().rev().fold(0, |v, &b| v << 8 | u64::from(b))
    }
    fn bytes(&mut self) -> &'a [u8] {
        let n = self.int(4) as usize;
        self.take(n)
    }
    fn text(&mut self) -> String {
        lossy(self.bytes())
    }
}

fn lossy(b: &[u8]) -> String {
    String::from_utf8_lossy(b).into_owned()
}

/// What was answered, as one number.
#[derive(Default)]
struct Sum(Vec<u8>);

impl Sum {
    fn int(&mut self, v: impl TryInto<u64>) {
        self.0.extend(v.try_into().ok().expect("a number").to_le_bytes());
    }
    fn bytes(&mut self, b: impl AsRef<[u8]>) {
        self.int(b.as_ref().len());
        self.0.extend_from_slice(b.as_ref());
    }
    fn done(&self) -> String {
        hex(&self.0)
    }
}

fn hex(b: &[u8]) -> String {
    format!("{:016x}", digest(b, 0))
}

fn sum_rows(rows: &[u32]) -> String {
    let mut s = Sum::default();
    rows.iter().for_each(|&r| s.int(r));
    s.done()
}

/// All that can be seen of an index.
fn whole(ix: &Index) -> String {
    let mut s = Sum::default();
    for i in 0..ix.len() {
        s.bytes(ix.path(i));
        for v in [u64::from(ix.rec[i]), ix.seq[i].into(), ix.flags[i].into(), ix.size[i], ix.mtime[i].into()] {
            s.int(v);
        }
    }
    ix.order.iter().for_each(|&r| s.int(r));
    format!("{} rows, {} live, {}, saved {}", ix.len(), ix.live(), s.done(), hex(&save(ix)))
}

fn changes(r: &mut Reader) -> Vec<Change> {
    let mut out = Vec::new();
    while r.more() {
        let kind = r.int(1);
        let rec = r.int(4) as u32;
        out.push(match kind {
            0 => Change::Gone(rec),
            1 => Change::Taken { rec, seq: r.int(2) as u16 },
            _ => Change::Set(
                (0..r.int(1))
                    .map(|_| Row {
                        rec,
                        seq: r.int(2) as u16,
                        parent: r.int(4) as u32,
                        flags: r.int(1) as u8,
                        size: r.int(8),
                        mtime: r.int(4) as u32,
                        name: r.bytes().to_vec(),
                    })
                    .collect(),
            ),
        });
    }
    out
}

fn query(ix: &Index, text: &str) -> String {
    let mut q = match parse(text, T0) {
        Ok(q) => q,
        Err(e) => return format!("wrong at {}: {}", e.at, e.why),
    };
    if asks_runs(&q) {
        q.counted = (3..ix.len()).step_by(7).filter(|&i| !ix.is_dead(i)).map(|i| (i as u32, (i % 5) as u32 + 1)).collect();
    }
    let stamp = AtomicU64::new(1);
    let bits = find_bits_in(ix, &q, br"c:\lists\work.efu", &stamp, 1);
    let n = count_bits(&bits);
    let rows = pick(&bits, ix, n, &stamp, 1);
    let mut out = format!("{n} hits {}", sum_rows(&rows));
    for by in [SortBy::Name, SortBy::Path, SortBy::Size, SortBy::Date] {
        let _ = write!(out, " {}", sum_rows(&order_by(ix, &rows, by)));
    }
    if q.dupe != 0 {
        let _ = write!(out, " dupes {}", sum_rows(&ix.dupes(&rows, q.dupe)));
    }
    let terms = highlight_terms(&q);
    let mut s = Sum::default();
    for &r in rows.iter().take(200) {
        for (from, to) in highlight_spans(ix.name(r as usize), &terms) {
            s.int(from);
            s.int(to);
        }
        s.int(99);
    }
    let _ = write!(out, " bold {} limit {}", s.done(), q.limit);
    for l in &q.late {
        out += if l.not { " not" } else { " late" };
        let _ = match &l.ask {
            Ask::Content { text, enc } => {
                let text: &[u8] = text.as_ref();
                let needle = Needle::for_encoding(text, *enc);
                // Each name, and then the same as UTF-16 of both kinds if it is ASCII.
                let mut found = Sum::default();
                for i in 0..ix.len().min(200) {
                    let mut hay = ix.name(i).to_vec();
                    hay.extend(ix.name(i).iter().flat_map(|&c| [0, c]));
                    hay.push(0);
                    found.int(u64::from(needle.found(&hay)));
                }
                write!(out, " content {} {} {}", hex(text), needle.longest, found.done())
            }
            Ask::Created { lo, hi } => write!(out, " created {lo} {hi}"),
            Ask::Accessed { lo, hi } => write!(out, " accessed {lo} {hi}"),
        };
    }
    let some: Vec<u32> = (0..ix.len().min(3)).map(|i| (i * 7 % ix.len()) as u32).collect();
    let _ = write!(out, " touched {}", any_match(ix, &q, &some));
    out
}

fn document(b: &[u8]) -> String {
    let n = b.len();
    let Some((at, len)) = directory(&b[n.saturating_sub(ZIP_TAIL)..], n) else { return "no directory".into() };
    let Some(parts) = text_parts(&b[at..at + len], n) else { return "bad parts".into() };
    let mut out = format!("{} parts", parts.len());
    for p in parts {
        if p.at + 30 > n {
            out += " outside";
            continue;
        }
        let Some(d) = part_data(p, &b[p.at..p.at + 30], n) else {
            out += " bad header";
            continue;
        };
        out += &match part_text(p, b[d..d + p.packed].to_vec()) {
            Some(t) => format!(" {} {}", t.len(), hex(&t)),
            None => " bad data".into(),
        };
    }
    out
}

fn journal(b: &[u8]) -> String {
    let (recs, bad) = ntfs::usn_records(b);
    let mut s = Sum::default();
    for r in &recs {
        [r.rec, r.seq.into(), r.parent, r.reason].iter().for_each(|&v| s.int(v));
    }
    for t in ntfs::touched(&recs) {
        [t.rec, t.seq.into(), t.parent, t.gone.into()].iter().for_each(|&v| s.int(v));
    }
    format!("{} records, {bad} bad, {}", recs.len(), s.done())
}

fn runs(got: Option<Vec<(u64, u64)>>) -> String {
    let Some(all) = got else { return "no runs".into() };
    let mut s = Sum::default();
    for (at, n) in &all {
        s.int(*at);
        s.int(*n);
    }
    format!("{} runs {}", all.len(), s.done())
}

/// File records, each with its number.
fn records(r: &mut Reader) -> String {
    let mut m = ntfs::Mft::new();
    let mut out = String::new();
    while r.more() {
        let rec = r.int(4) as u32;
        let mut b = r.bytes().to_vec();
        out += &runs(ntfs::mft_runs(&mut b.clone()));
        out += ", ";
        m.add(rec, &mut b, "C:");
    }
    let _ = write!(out, "{} bad, ", m.bad);
    out + &whole(&m.finish().finish())
}

fn above(path: &str) -> &str {
    path.rsplit_once('\\').map_or("", |p| p.0)
}

/// Events, then the paths that are there afterwards. A new folder is filled in as a scan would. Says whether the index is right:
/// whether it has these paths and no others.
fn follow(ix: &mut Index, r: &mut Reader) -> String {
    let events: Vec<Event> = (0..r.int(4)).map(|_| Event { kind: r.int(4) as u32, path: r.text() }).collect();
    let mut paths = Vec::new();
    while r.more() {
        let dir = r.int(1) == 1;
        paths.push((r.text(), dir));
    }
    let there: HashMap<&str, bool> = paths.iter().map(|p| (&p.0[..], p.1)).collect();
    let flags = |dir| if dir { F_DIR } else { 0 };
    let t = trace(&events);
    let mut s = Sum::default();
    for (from, to) in &t.moves {
        s.bytes(from);
        s.bytes(to);
    }
    t.touched.iter().for_each(|p| s.bytes(p));
    ix.move_folders(&t.moves);
    let fact = |p: &String| match there.get(&p[..]) {
        Some(&dir) => Fact::Here { flags: flags(dir), size: p.len() as u64, mtime: 7, link: false },
        None => Fact::Gone,
    };
    let facts: Vec<Fact> = t.touched.iter().map(fact).collect();
    let (_, mut fresh) = ix.settle_paths(&t.touched, &facts);
    fresh.sort();
    for top in &fresh {
        let mut b = Builder::new();
        let _ = b.add(ROOT_REC, 0, ROOT_REC, F_DIR, 0, 0, b"X:");
        let mut recs = HashMap::from([(&top[..], ROOT_REC)]);
        for ((p, dir), rec) in paths.iter().zip(17..) {
            if p.strip_prefix(&top[..]).is_none_or(|rest| !rest.starts_with('\\')) {
                continue;
            }
            let up = recs.get(above(p)).copied().unwrap_or(NONE);
            let _ = b.add(rec, 0, up, flags(*dir), p.len() as u64, 7, &p.as_bytes()[above(p).len() + 1..]);
            recs.insert(p, rec);
        }
        ix.graft(top, &b);
    }
    let mut live: Vec<String> =
        (0..ix.len()).filter(|&i| !ix.is_dead(i)).map(|i| format!("{} {} {}", ix.path(i), ix.flags[i], ix.size[i])).collect();
    live.sort();
    let mut have: Vec<String> = (0..ix.len())
        .filter(|&i| !ix.is_dead(i) && ix.parent[i] != NONE)
        .map(|i| format!("{} {}", ix.path(i), u8::from(ix.is_dir(i))))
        .collect();
    let mut want: Vec<String> = paths.iter().map(|(p, dir)| format!("X:\\{p} {}", u8::from(*dir))).collect();
    have.sort();
    want.sort();
    let right = if have == want { "right" } else { "wrong" };
    format!("{right} {} {} live {}", s.done(), live.len(), hex(live.join("\n").as_bytes()))
}

/// Lines with one verb each, for the counts of opened files and one's own filters.
fn lists(ix: &Index, text: &str) -> String {
    let lines: Vec<&str> = text.split('\u{1}').collect();
    let mut r = Runs::parse(lines[0], lines[1] == "exact");
    let mut own = Vec::new();
    let mut s = Sum::default();
    for l in lines {
        r.add(l);
        s.int(r.of(l));
        r.moved(l, &format!("{l}.moved"));
        if l.len() > 4 {
            r.moved(above(l), r"C:\else");
        }
        s.bytes(r.text());
        if let Some((name, query)) = definition(l) {
            set_own(&mut own, &name, &query);
            s.bytes(name);
        }
        s.bytes(expand(l, &own));
        s.bytes(newer_release(l.as_bytes(), "0.2.1").unwrap_or("-".into()));
        s.int(u64::from(is_word(l)));
        ix.rows_at(l.as_bytes()).iter().for_each(|&row| s.int(row));
    }
    for (row, count) in r.rows(ix) {
        s.int(row);
        s.int(count);
    }
    format!("{} counts, {} filters, {}", r.len(), own.len(), s.done())
}

fn hidden(ix: &Index, text: &str) -> String {
    let bits = ix.hidden(&Hide::new(&text.split('\u{1}').collect::<Vec<_>>()));
    let rows: Vec<u32> = (0..ix.len()).filter(|&i| !ix.is_dead(i) && is_hidden(&bits, i)).map(|i| i as u32).collect();
    format!("{} hidden {}", rows.len(), sum_rows(&rows))
}

fn main() {
    let path = std::env::args().nth(1).expect("a file with questions");
    let all = std::fs::read(path).expect("the questions");
    let mut all = Reader(&all);
    let mut ix = Index::new();
    let mut out = String::new();
    for n in 0.. {
        if !all.more() {
            break;
        }
        let kind = all.int(1) as u8;
        let b = all.bytes();
        let say = match kind {
            b'F' => hex(&fold_text(b)),
            b'I' => match load(b) {
                Ok(now) => {
                    ix = now;
                    whole(&ix)
                }
                Err(e) => {
                    ix = Index::new();
                    format!("refused: {}", e.why)
                }
            },
            b'S' => {
                ix = bench::synthetic(Reader(b).int(8));
                whole(&ix)
            }
            b'C' => {
                let hits = ix.apply(&changes(&mut Reader(b)));
                format!("{} {}", sum_rows(&hits), whole(&ix))
            }
            b'Q' => query(&ix, &lossy(b)),
            b'P' => match pdf_text(b, || false) {
                Some(t) => format!("{} {} {}", t.text.len(), t.whole, hex(&t.text)),
                None => "nothing".into(),
            },
            b'Z' => document(b),
            b'X' => hex(&plain_text(b.to_vec())),
            b'E' => match read_efu(b, r"D:\lists") {
                Some(list) => {
                    list.iter().fold(format!("{} lists", list.len()), |text, (label, one)| format!("{text} {label} {}", whole(one)))
                }
                None => "refused".into(),
            },
            b'J' => journal(b),
            b'M' => records(&mut Reader(b)),
            b'R' => runs(ntfs::runs(b)),
            b'V' => {
                let mut s = Sum::default();
                for e in reported(b) {
                    s.int(e.kind);
                    s.bytes(e.path);
                }
                s.done()
            }
            b'D' => follow(&mut ix, &mut Reader(b)),
            b'L' => lists(&ix, &lossy(b)),
            b'H' => hidden(&ix, &lossy(b)),
            _ => "unknown".into(),
        };
        let _ = writeln!(out, "{n} {} {say}", kind as char);
    }
    print!("{out}");
}
