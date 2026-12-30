//! The counts of how often files were opened from the results, as they are remembered between two starts.

use crate::index::Index;
use crate::text::lower;
use std::collections::HashMap;

/// How many files are remembered.
pub const MAX_RUNS: usize = 2000;
const MAX_COUNT: u32 = 1_000_000_000;

/// `key` is what two paths of one file have in common: the path in small letters, or as it is if capitals matter.
#[derive(Clone, Debug)]
struct Run {
    key: String,
    path: String,
    count: u32,
}

#[derive(Clone, Debug, Default)]
pub struct Runs {
    /// The one opened last is at the end. There is no time in it.
    list: Vec<Run>,
    by_key: HashMap<String, u32>,
    /// Not on the disk yet.
    pub news: bool,
    /// `A.txt` and `a.txt` are two files, as on Linux.
    pub exact: bool,
}

/// What follows `folder` and a separator in `path`.
fn inside<'a>(path: &'a str, folder: &str) -> Option<&'a str> {
    path.strip_prefix(folder)?.strip_prefix('\\')
}

impl Runs {
    fn key_of(&self, path: &str) -> String {
        if self.exact { path.to_owned() } else { lower(path) }
    }

    /// Reads lines such as `12<tab>C:\a.txt`. Anything else is passed over.
    pub fn parse(text: &str, exact: bool) -> Runs {
        let mut r = Runs { exact, ..Runs::default() };
        for line in text.split('\n') {
            let line = line.strip_suffix('\r').unwrap_or(line);
            let Some((n, path)) = line.split_once('\t') else { continue };
            if path.is_empty() || path.len() >= 100_000 || !n.bytes().all(|c| c.is_ascii_digit()) {
                continue;
            }
            if let Ok(n @ 1..=MAX_COUNT) = n.parse() {
                r.put(path, n);
            }
        }
        r
    }

    pub fn text(&self) -> String {
        self.list.iter().map(|x| format!("{}\t{}\n", x.count, x.path)).collect()
    }

    pub fn len(&self) -> usize {
        self.list.len()
    }
    pub fn is_empty(&self) -> bool {
        self.list.is_empty()
    }

    /// How often a file was opened.
    pub fn of(&self, path: &str) -> u32 {
        if self.list.is_empty() { 0 } else { self.by_key.get(&self.key_of(path)).copied().unwrap_or(0) }
    }

    /// Puts a file at the end with this count. If there are too many, the one opened least goes, and of those the oldest.
    fn put(&mut self, path: &str, count: u32) {
        let key = self.key_of(path);
        if self.by_key.contains_key(&key) {
            self.list.retain(|x| x.key != key);
        }
        if self.list.len() >= MAX_RUNS
            && let Some((least, _)) = self.list.iter().enumerate().min_by_key(|x| x.1.count)
        {
            let gone = self.list.remove(least);
            self.by_key.remove(&gone.key);
        }
        self.by_key.insert(key.clone(), count);
        self.list.push(Run { key, path: path.to_owned(), count });
    }

    /// Counts that a file was opened.
    pub fn add(&mut self, path: &str) {
        self.put(path, (self.of(path) + 1).min(MAX_COUNT));
        self.news = true;
    }

    /// Follows a file or folder that was renamed, with what is in it. What had the new name before is gone.
    pub fn moved(&mut self, from: &str, to: &str) {
        let (was, now) = (self.key_of(from), self.key_of(to));
        let before = self.list.len();
        // Only other capitals: that is still the same file.
        if was != now {
            self.list.retain(|x| x.key != now && inside(&x.key, &now).is_none());
        }
        let mut changed = self.list.len() != before;
        for i in 0..self.list.len() {
            let x = &self.list[i];
            let path = if x.key == was {
                to.to_owned()
            } else {
                // Both paths come from the index, so the folder is written the same way in both.
                match x.path.strip_prefix(from) {
                    Some(rest) if !rest.is_empty() && inside(&x.key, &was).is_some() => format!("{to}{rest}"),
                    _ => continue,
                }
            };
            self.list[i].key = self.key_of(&path);
            self.list[i].path = path;
            changed = true;
        }
        if changed {
            self.news = true;
            self.by_key = self.list.iter().map(|x| (x.key.clone(), x.count)).collect();
        }
    }

    /// Forgets them all.
    pub fn clear(&mut self) {
        self.list.clear();
        self.by_key.clear();
        self.news = true;
    }

    /// The rows of an index that were opened, and how often.
    pub fn rows(&self, ix: &Index) -> Vec<(u32, u32)> {
        let mut out = Vec::new();
        for x in &self.list {
            let mut rows = ix.rows_at(x.path.as_bytes());
            if self.exact {
                rows.retain(|&r| {
                    let mut path = Vec::new();
                    ix.path_into(r as usize, &mut path);
                    path == x.path.as_bytes()
                });
            }
            out.extend(rows.into_iter().map(|r| (r, x.count)));
        }
        out
    }
}
