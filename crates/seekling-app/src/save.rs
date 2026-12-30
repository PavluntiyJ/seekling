//! Saves the results on screen as a file.

use crate::files::{keep_focus, used};
use crate::names::{ext_of, split_path};
use crate::rows::time_text;
use crate::shared::{Found, Shared};
use crate::ui::{Look, data, tell};
use crate::win::{MB_ICONWARNING, ask_save};
use seekling_engine::{EFU_HEADER, F_DIR, F_HIDDEN, F_REPARSE, F_SYSTEM, efu_line};
use std::fmt::Write as _;
use std::io::{Result, Write};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Csv,
    Txt,
    Efu,
}

/// A cell of a table in quotes. A spreadsheet takes one that starts like a formula for one, quotes or not, so a `'` goes in front. A full path
/// starts with a drive or `\\`, but an index or list that was tampered with can hold any text in its place.
fn cell(text: &str) -> String {
    let guard = if text.starts_with(['=', '+', '-', '@', '\t', '\r', '\n']) { "'" } else { "" };
    format!("\"{guard}{}\"", text.replace('"', "\"\""))
}

/// One line of a table. `.efu` and `.txt` are read back by programs, so only a table is changed.
pub fn table_line(path: &str, dir: bool, size: u64, date: &str) -> String {
    let bytes = if dir { String::new() } else { size.to_string() };
    format!("{},{bytes},{date}\r\n", cell(path))
}

/// The attributes of a file as Windows numbers them.
fn attributes(flags: u8) -> u32 {
    [(F_DIR, 0x10), (F_HIDDEN, 2), (F_SYSTEM, 4), (F_REPARSE, 0x400)].iter().filter(|f| flags & f.0 != 0).map(|f| f.1).sum()
}

/// Lines for `n` results from `from` on. Nothing once the results aren't what they were.
pub fn lines(s: &Shared, found: &Found, from: usize, n: usize, kind: Kind) -> Option<String> {
    let mut rows = Vec::new();
    {
        let d = s.db();
        for i in from..found.rows.len().min(from + n) {
            let (v, r) = d.row(found, i)?;
            rows.push((v.ix.path(r), v.ix.size[r], v.ix.mtime[r], v.ix.flags[r]));
        }
    }
    let mut out = String::new();
    for (path, size, mtime, flags) in rows {
        let dir = flags & F_DIR != 0;
        match kind {
            Kind::Efu => out += &efu_line(&path, dir, size, mtime, attributes(flags)),
            Kind::Csv => out += &table_line(&path, dir, size, &time_text(mtime)),
            // Writing to a string doesn't fail.
            Kind::Txt => _ = write!(out, "{path}\r\n"),
        }
    }
    Some(out)
}

/// Writes every result, a few at a time, so that a long list neither fills the memory nor holds up the index. False if the results changed
/// meanwhile.
fn write(l: &Look, path: &str, kind: Kind) -> Result<bool> {
    let mut f = std::fs::File::create(path)?;
    f.write_all(match kind {
        Kind::Efu => EFU_HEADER.as_bytes(),
        // The mark in front makes a spreadsheet read it as UTF-8.
        Kind::Csv => "\u{FEFF}Path,Size,Modified\r\n".as_bytes(),
        Kind::Txt => b"",
    })?;
    // Counted now, because the list went on changing while the question was open.
    let n = data(|d| d.found.rows.len()).unwrap_or_default();
    for from in (0..n).step_by(4096) {
        let Some(text) = data(|d| lines(l.s, &d.found, from, 4096, kind)).flatten() else { return Ok(false) };
        f.write_all(text.as_bytes())?;
    }
    Ok(true)
}

/// Saves every result on screen: `.efu` as a file list, `.csv` as a table, otherwise one path to a line.
pub fn save_list(l: &Look) {
    let Some(path) = keep_focus(|| ask_save(l.main)) else { return };
    let kind = match ext_of(split_path(&path).1).as_str() {
        "efu" => Kind::Efu,
        "csv" => Kind::Csv,
        _ => Kind::Txt,
    };
    let done = write(l, &path, kind);
    used(l);
    match done {
        Err(_) => tell(&format!("The list could not be saved.\n\n{path}"), MB_ICONWARNING),
        Ok(false) => {
            tell("The results changed while the list was being saved, so it is not complete. Please save it again.", MB_ICONWARNING)
        }
        Ok(true) => {}
    }
}
