//! `.efu` file lists: CSV tables of paths with their sizes, dates and attributes. A list can come from anywhere, so every
//! field in it is checked here.

use crate::document::has_extension;
use crate::guard::guarded;
use crate::index::*;
use crate::ntfs;
use crate::query::{days_from, dec_u64, month_end};
#[cfg(test)]
use crate::text::upper_char;
use crate::text::{lossy_owned, lower};
use std::collections::HashMap;

pub const EFU_HEADER: &str = "Filename,Size,Date Modified,Date Created,Attributes\r\n";
pub const EFU_MAX_FILE: usize = 536_870_912;
/// The most rows of a list, and of the indexes made of it, which also have the folders that the list only names on the way. The shortest
/// row is two bytes long and takes many times that in an index.
const MAX_ROWS: usize = 16_777_216;
/// Windows has no longer paths.
const MAX_FIELD: usize = 32_768 * 3;
const FILETIME_EPOCH_DIFF: u64 = 11_644_473_600;

/// One row of a list.
struct Entry<'a> {
    path: &'a str,
    size: u64,
    mtime: u32,
    attrs: u32,
}

pub fn is_efu(path: &[u8]) -> bool {
    has_extension(path, "efu")
}

/// One line of a list. When a file was made is not in the index, so that column stays empty. A time of zero means unknown and
/// stays empty too.
pub fn efu_line(path: &str, dir: bool, size: u64, mtime: u32, attrs: u32) -> String {
    let size = if dir { String::new() } else { size.to_string() };
    // The 100 ns since 1601 that a list has.
    let time = if mtime == 0 { String::new() } else { ((u64::from(mtime) + FILETIME_EPOCH_DIFF) * 10_000_000).to_string() };
    format!("\"{}\",{size},{time},,{attrs}\r\n", path.replace('"', "\"\""))
}

/// Reads one row of CSV at `at` and goes past the end of its line. Nothing at the end of the input, and for a quote that is
/// never closed or too many fields.
fn csv_row(d: &[u8], at: &mut usize) -> Option<Vec<String>> {
    if *at >= d.len() {
        return None;
    }
    let ends = |c: Option<&u8>| matches!(c, None | Some(b',' | b'\r' | b'\n'));
    let mut fields = Vec::new();
    loop {
        if fields.len() >= 64 {
            return None;
        }
        let mut buf = Vec::new();
        let mut put = |c: u8| {
            if c != 0 && buf.len() < MAX_FIELD {
                buf.push(c);
            }
        };
        if d.get(*at) == Some(&b'"') {
            loop {
                *at += 1;
                let &c = d.get(*at)?;
                if c == b'"' {
                    *at += 1;
                    // Two of them stand for one.
                    if d.get(*at) != Some(&b'"') {
                        break;
                    }
                }
                put(c);
            }
            while !ends(d.get(*at)) {
                *at += 1;
            }
        } else {
            while !ends(d.get(*at)) {
                put(d[*at]);
                *at += 1;
            }
        }
        fields.push(lossy_owned(buf));
        if d.get(*at) != Some(&b',') {
            break;
        }
        *at += 1;
    }
    *at += usize::from(d.get(*at) == Some(&b'\r'));
    *at += usize::from(d.get(*at) == Some(&b'\n'));
    Some(fields)
}

/// A whole number, or zero for anything else.
fn number(s: &str) -> u64 {
    dec_u64(s.trim_ascii()).unwrap_or(0)
}

/// A date: the 100 ns since 1601, or `YYYY-MM-DD` with or without `Thh:mm:ss`. Zero if it is neither.
fn parse_date(s: &str) -> u32 {
    let t = s.trim_ascii().as_bytes();
    if t.iter().any(|&c| c == b'-' || c == b'T') {
        return iso_date(t).and_then(|v| u32::try_from(v).ok()).filter(|&v| v != u32::MAX).unwrap_or(0);
    }
    ntfs::unix_time(number(s))
}

fn iso_date(t: &[u8]) -> Option<i64> {
    let digits =
        |from: usize, to: usize| t.get(from..to)?.iter().try_fold(0i64, |v, &c| c.is_ascii_digit().then(|| v * 10 + i64::from(c - b'0')));
    let mark = |at: usize, c: &[u8]| t.get(at).is_some_and(|x| c.contains(x));
    let (y, m, d) = (digits(0, 4)?, digits(5, 7)?, digits(8, 10)?);
    if !mark(4, b"-") || !mark(7, b"-") || !(1970..=2105).contains(&y) || !(1..=12).contains(&m) || d < 1 {
        return None;
    }
    let day = days_from(y, m, d);
    if day >= month_end(y, m) {
        return None;
    }
    let mut sec = 0;
    if t.len() >= 19 && mark(10, b"T ") && mark(13, b":") && mark(16, b":") {
        let (h, m, s) = (digits(11, 13)?, digits(14, 16)?, digits(17, 19)?);
        if h > 23 || m > 59 || s > 59 {
            return None;
        }
        sec = h * 3600 + m * 60 + s;
    }
    Some(day * 86_400 + sec)
}

/// Windows attributes, as a decimal number or a hexadecimal one after `0x`.
fn parse_attrs(s: &str) -> u32 {
    let t = lower(s.trim_ascii());
    match t.strip_prefix("0x") {
        Some(hex) if hex.len() <= 8 && hex.bytes().all(|c| c.is_ascii_hexdigit()) => u32::from_str_radix(hex, 16).unwrap_or(0),
        Some(_) => 0,
        None => u32::try_from(number(&t)).unwrap_or(0),
    }
}

/// A drive or share, and the names below it. `base` is the folder of the list, for paths that don't start at a drive. Nothing
/// for what is no path in the file system, such as the address of a web page.
fn split_path(path: &str, base: &str) -> Option<(String, Vec<String>)> {
    let mut p = path.replace('/', "\\");
    if p.as_bytes().get(1) != Some(&b':') && !p.starts_with("\\\\") {
        if path.contains("://") {
            return None;
        }
        p = format!("{base}\\{p}");
    }
    let share = p.starts_with("\\\\");
    let top = if share { 2 } else { 1 };
    let mut names: Vec<&str> = Vec::new();
    for n in p.split('\\') {
        match n {
            "" | "." => {}
            ".." if names.len() > top => drop(names.pop()),
            ".." => {}
            _ => names.push(n),
        }
    }
    // The index gives up on anything deeper.
    if names.len() >= MAX_DEPTH || names.len() < top {
        return None;
    }
    let below = names.split_off(top).into_iter().map(Into::into).collect();
    if share {
        return Some((format!("\\\\{}\\{}", names[0], names[1]), below));
    }
    let drive = matches!(names[0].as_bytes(), [c, b':'] if c.is_ascii_alphabetic());
    drive.then(|| (names[0].to_ascii_uppercase(), below))
}

/// The rows of one drive or share while a list is read. The record of a row is its number and 15.
///
/// A folder is found by the record above it and its own name in lower case. Whole paths as keys would take memory with the
/// square of the depth.
struct Tree {
    root: String,
    b: Builder,
    dirs: HashMap<(u32, String), u32>,
    /// The folders of the row before, as written: lists are mostly in order, and those need no lookup.
    last: Vec<(String, u32)>,
    full: bool,
}

const FIRST: u32 = 15;

impl Tree {
    fn new(root: String) -> Tree {
        let mut b = Builder::new();
        let full = !b.add(ROOT_REC, 5, ROOT_REC, F_DIR, 0, 0, root.as_bytes());
        Tree { root, b, dirs: HashMap::new(), last: vec![], full }
    }

    fn add(&mut self, parent: u32, flags: u8, size: u64, mtime: u32, name: &str) -> u32 {
        let rec = self.b.len() as u32 + FIRST;
        self.full |= !self.b.add(rec, 1, parent, flags, size, mtime, name.as_bytes());
        rec
    }

    /// The record of the folder with these names, made with those above it where the list has no row for them.
    fn folder(&mut self, names: &[String]) -> u32 {
        let same = self.last.iter().zip(names).take_while(|(a, b)| a.0 == **b).count();
        let mut up = if same > 0 { self.last[same - 1].1 } else { ROOT_REC };
        if same == names.len() {
            return up;
        }
        self.last.truncate(same);
        for name in &names[same..] {
            let key = (up, lower(name));
            up = match self.dirs.get(&key) {
                Some(&rec) => rec,
                None => {
                    let rec = self.add(up, F_DIR, 0, 0, name);
                    self.dirs.insert(key, rec);
                    rec
                }
            };
            self.last.push((name.clone(), up));
        }
        up
    }

    fn put(&mut self, names: &[String], e: &Entry, dir: bool) {
        let Some((name, above)) = names.split_last() else { return };
        let flags = ntfs::flags_of(e.attrs);
        if !dir {
            let up = self.folder(above);
            self.add(up, flags & !F_DIR, e.size, e.mtime, name);
            return;
        }
        // It may be there already, because of a file in it that the list has first.
        let row = (self.folder(names) - FIRST) as usize;
        if row < self.b.len() {
            self.b.flags[row] = (self.b.flags[row] & F_WIDE) | flags | F_DIR;
            self.b.mtime[row] = e.mtime;
        }
    }
}

/// An index for every drive and share in a list. `base` is the folder the list is in. Nothing if it is too large or long, has no
/// column with names, or ends in the middle of a field.
pub fn read_efu(data: &[u8], base: &str) -> Option<Vec<(String, Index)>> {
    read_capped(data, base, EFU_MAX_FILE, MAX_ROWS)
}

/// `read_efu` with the largest size and the most rows given, so that a test needs no list of that size.
pub(crate) fn read_capped(data: &[u8], base: &str, max: usize, most: usize) -> Option<Vec<(String, Index)>> {
    guarded(|| {
        if data.len() > max {
            return None;
        }
        let data = data.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(data);
        let mut at = 0;
        let head: Vec<String> = csv_row(data, &mut at)?.iter().map(|h| lower(h.trim_ascii())).collect();
        // Of two columns with one name the last counts.
        let column = |name: &str| head.iter().rposition(|h| h == name);
        let path = column("filename")?;
        let (size, mtime, attrs) = (column("size"), column("date modified"), column("attributes"));
        let mut trees: Vec<Tree> = Vec::new();
        let mut at_root: HashMap<String, usize> = HashMap::new();
        let (mut lines, mut rows) = (0, 0);
        while at < data.len() {
            lines += 1;
            if lines > most || rows > most {
                return None;
            }
            let row = csv_row(data, &mut at)?;
            let field = |k: Option<usize>| k.and_then(|k| row.get(k)).map_or("", |f| &f[..]);
            let e = Entry {
                path: field(Some(path)),
                size: number(field(size)),
                mtime: parse_date(field(mtime)),
                attrs: parse_attrs(field(attrs)),
            };
            if e.path.is_empty() {
                continue;
            }
            let Some((root, names)) = split_path(e.path, base) else { continue };
            let key = lower(&root);
            let k = match at_root.get(&key) {
                Some(&k) => k,
                // No computer has this many, and each costs an index.
                None if trees.len() >= 256 => continue,
                None => {
                    trees.push(Tree::new(root));
                    at_root.insert(key, trees.len() - 1);
                    trees.len() - 1
                }
            };
            let before = trees[k].b.len();
            trees[k].put(&names, &e, e.attrs & 0x10 != 0 || e.path.ends_with(['\\', '/']));
            if trees[k].full {
                return None;
            }
            rows += trees[k].b.len() - before;
        }
        if rows > most {
            return None;
        }
        Some(trees.into_iter().map(|t| (t.root, t.b.finish())).collect())
    })
}

/// Here because only this file can call the methods of `Tree`.
#[test]
fn the_folders_of_a_deep_list_take_memory_in_step_with_its_length() {
    let names: Vec<String> = (0..500).map(|i| format!("Folder{i}")).collect();
    let written: usize = names.iter().map(|n| n.len() + 1).sum();
    let mut t = Tree::new("C:".into());
    let top = t.folder(&names);
    // A key has the name of its folder and nothing of those above.
    assert_eq!(t.b.len(), 501);
    assert!(t.dirs.keys().map(|k| k.1.len()).sum::<usize>() <= written);
    // The same folders in other capitals are found again, and so are those on the way after another branch.
    let upper: Vec<String> = names.iter().map(|n| n.chars().map(upper_char).collect()).collect();
    assert_eq!(t.folder(&upper), top);
    let other = ["x".to_owned(), "y".to_owned()];
    let y = t.folder(&other);
    assert_eq!((t.folder(&names), t.folder(&other), t.b.len()), (top, y, 503));
}
