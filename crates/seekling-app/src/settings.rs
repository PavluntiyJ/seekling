//! What the window remembers, without any Windows calls.

use crate::names::{plain_parts, split_path};
use seekling_engine::{definition, is_efu, lower, set_own};
use std::fmt::Write;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Theme {
    #[default]
    System,
    Light,
    Dark,
}

#[derive(Clone, Debug)]
pub struct Settings {
    pub theme: Theme,
    /// Closing the window keeps the app in the notification area.
    pub tray: bool,
    /// Such as `ctrl+alt+space`; empty for none.
    pub hotkey: String,
    pub x: i32,
    pub y: i32,
    /// Zero means the window has no remembered place yet.
    pub w: i32,
    pub h: i32,
    pub max: bool,
    /// Column widths at 96 dpi: name, path, size, type, modified.
    pub cols: [i32; 5],
    pub sort: usize,
    pub desc: bool,
    /// Drives not to index, such as `D:`.
    pub skip: Vec<String>,
    /// Experimental drives, ones Windows can't read by itself, that are switched on. One in `skip` too is off.
    pub include: Vec<String>,
    /// Folders hidden from the results: full paths, or bare names for every folder called that.
    pub hide: Vec<String>,
    /// Searches to come back to.
    pub saved: Vec<String>,
    /// Filters of the user's own: a word, and the search it stands for.
    pub own: Vec<(String, String)>,
    /// Folders that are indexed by themselves, here or on a server.
    pub folders: Vec<String>,
    /// `.efu` file lists that are searched too.
    pub lists: Vec<String>,
    /// What was searched for is bold in the names.
    pub highlight: bool,
    /// Two more columns. The index doesn't have these dates, so they are asked for while they are on screen.
    pub show_created: bool,
    pub show_accessed: bool,
    /// The column with how often a file was opened, and whether that is counted at all.
    pub show_runs: bool,
    pub count_runs: bool,
    /// Whether to look for a newer version once a day. `None` until the user has answered, and then nothing is looked for.
    pub updates: Option<bool>,
    /// The day that was last done, counted from 1970, and the version the user was told about.
    pub checked: u64,
    pub told: String,
}

impl Default for Settings {
    fn default() -> Settings {
        Settings {
            theme: Theme::System,
            tray: false,
            hotkey: String::new(),
            x: 0,
            y: 0,
            w: 0,
            h: 0,
            max: false,
            cols: [280, 420, 84, 130, 126],
            sort: 0,
            desc: false,
            skip: vec![],
            include: vec![],
            hide: vec![],
            saved: vec![],
            own: vec![],
            folders: vec![],
            lists: vec![],
            highlight: true,
            show_created: false,
            show_accessed: false,
            show_runs: false,
            count_runs: true,
            updates: None,
            checked: 0,
            told: String::new(),
        }
    }
}

pub const MAX_FOLDERS: usize = 50;
pub const MAX_LISTS: usize = 50;
pub const MAX_SAVED: usize = 50;
/// How many recent searches are remembered. They are never written to the disk.
pub const MAX_RECENT: usize = 20;
/// How many folders can be hidden. Every one is looked for whenever an index changes.
pub const MAX_HIDE: usize = 200;

/// A number from `lo` to `hi`, or what was there before.
fn number<T: std::str::FromStr + PartialOrd>(s: &str, lo: T, hi: T, was: T) -> T {
    s.parse().ok().filter(|n| (lo..=hi).contains(n)).unwrap_or(was)
}

/// Drive letters in a list such as `d:, F:`; anything else in it is passed over.
fn drive_list(val: &str) -> impl Iterator<Item = String> {
    val.split(',')
        .map(str::trim_ascii)
        .filter(|d| matches!(d.as_bytes(), [c, b':'] if c.is_ascii_alphabetic()))
        .map(str::to_ascii_uppercase)
}

/// Adds what isn't empty and not there yet, up to a number.
fn add_once(list: &mut Vec<String>, text: &str, most: usize) {
    if !text.is_empty() && list.len() < most && !list.iter().any(|x| x == text) {
        list.push(text.to_owned());
    }
}

impl Settings {
    /// Reads settings. Unknown keys and bad values are passed over.
    pub fn parse(text: &str) -> Settings {
        let mut s = Settings::default();
        for line in text.lines() {
            let Some((key, val)) = line.split_once('=') else { continue };
            let val = val.trim_ascii();
            match key.trim_ascii() {
                "theme" => {
                    s.theme = match val {
                        "light" => Theme::Light,
                        "dark" => Theme::Dark,
                        _ => Theme::System,
                    }
                }
                "tray" => s.tray = val == "1",
                "hotkey" if hotkey(val).is_some() => s.hotkey = val.to_owned(),
                "x" => s.x = number(val, -32000, 32000, s.x),
                "y" => s.y = number(val, -32000, 32000, s.y),
                "w" => s.w = number(val, 0, 32000, s.w),
                "h" => s.h = number(val, 0, 32000, s.h),
                "max" => s.max = val == "1",
                "sort" => s.sort = number(val, 0, 7, 0),
                "desc" => s.desc = val == "1",
                "cols" => {
                    let parts: Vec<&str> = val.split(',').collect();
                    if parts.len() == s.cols.len() {
                        for (c, p) in s.cols.iter_mut().zip(parts) {
                            *c = number(p.trim_ascii(), 20, 4000, *c);
                        }
                    }
                }
                "skip" => s.skip.extend(drive_list(val)),
                "include" => s.include.extend(drive_list(val)),
                "filter" => {
                    if let Some((name, query)) = definition(val) {
                        set_own(&mut s.own, &name, &query);
                    }
                }
                "saved" => add_once(&mut s.saved, val, MAX_SAVED),
                // One to a line, because a comma can be part of a name.
                "hide" => add_hidden(&mut s.hide, val),
                "folder" => _ = add_folder(&mut s, val),
                "filelist" => _ = add_list(&mut s, val),
                "highlight" => s.highlight = val != "0",
                "show_created" => s.show_created = val == "1",
                "show_accessed" => s.show_accessed = val == "1",
                "show_runs" => s.show_runs = val == "1",
                "count_runs" => s.count_runs = val != "0",
                "updates" => {
                    s.updates = match val {
                        "1" => Some(true),
                        "0" => Some(false),
                        _ => None,
                    }
                }
                "checked" => s.checked = number(val, 0, 1_000_000, 0),
                "told" if val.len() <= 20 => s.told = val.to_owned(),
                _ => {}
            }
        }
        s
    }

    pub fn text(&self) -> String {
        let theme = match self.theme {
            Theme::System => "system",
            Theme::Light => "light",
            Theme::Dark => "dark",
        };
        let flag = u8::from;
        let mut out = String::new();
        // Writing to a string doesn't fail.
        let mut put = |key: &str, val: &dyn std::fmt::Display| _ = writeln!(out, "{key}={val}");
        put("theme", &theme);
        put("tray", &flag(self.tray));
        put("hotkey", &self.hotkey);
        put("x", &self.x);
        put("y", &self.y);
        put("w", &self.w);
        put("h", &self.h);
        put("max", &flag(self.max));
        put("cols", &self.cols.map(|c| c.to_string()).join(","));
        put("sort", &self.sort);
        put("desc", &flag(self.desc));
        put("skip", &self.skip.join(","));
        put("include", &self.include.join(","));
        put("highlight", &flag(self.highlight));
        put("show_created", &flag(self.show_created));
        put("show_accessed", &flag(self.show_accessed));
        put("show_runs", &flag(self.show_runs));
        put("count_runs", &flag(self.count_runs));
        if let Some(on) = self.updates {
            put("updates", &flag(on));
            put("checked", &self.checked);
            put("told", &self.told);
        }
        self.hide.iter().for_each(|f| put("hide", f));
        self.folders.iter().for_each(|f| put("folder", f));
        self.lists.iter().for_each(|f| put("filelist", f));
        self.own.iter().for_each(|(name, query)| put("filter", &format!("{name}:={query}")));
        self.saved.iter().for_each(|q| put("saved", q));
        out
    }

    /// The folders on servers that the user added, and those that hold a file list the user added.
    pub fn shares(&self) -> Vec<String> {
        let folders = self.folders.iter().map(String::as_str);
        let lists = self.lists.iter().filter(|f| f.starts_with(r"\\")).map(|f| split_path(f).0);
        folders.filter(|f| f.starts_with(r"\\")).chain(lists).map(str::to_owned).collect()
    }

    /// Switches a drive on or off, as "Indexed drives" shows it.
    pub fn set_drive(&mut self, fs: &str, label: &str, on: bool) {
        if foreign(fs) {
            self.include.retain(|x| x != label);
            if on {
                self.include.push(label.to_owned());
                self.skip.retain(|x| x != label);
            }
        } else {
            self.skip.retain(|x| x != label);
            if !on {
                self.skip.push(label.to_owned());
            }
        }
    }
}

/// Whether Windows needs another driver, such as WinBtrfs, to read this file system. Drives like that are experimental: off until
/// switched on, and never scanned without a yes.
pub fn foreign(fs: &str) -> bool {
    !["ntfs", "refs", "fat", "fat32", "exfat"].iter().any(|own| own.eq_ignore_ascii_case(fs))
}

/// Whether a drive is to be indexed. One in both lists is off.
pub fn wanted(fs: &str, label: &str, skip: &[String], include: &[String]) -> bool {
    let has = |list: &[String]| list.iter().any(|x| x == label);
    !has(skip) && (!foreign(fs) || has(include))
}

/// Win32 modifiers and key of a shortcut such as `ctrl+shift+f`. At least one modifier is needed.
pub fn hotkey(text: &str) -> Option<(u32, u32)> {
    let (mut mods, mut key) = (0, 0);
    for raw in text.split('+') {
        let p = raw.trim_ascii().to_ascii_lowercase();
        match (p.as_str(), p.as_bytes()) {
            ("alt", _) => mods |= 1,
            ("ctrl", _) => mods |= 2,
            ("shift", _) => mods |= 4,
            ("win", _) => mods |= 8,
            _ if key != 0 => return None,
            ("space", _) => key = 0x20,
            (_, &[c]) if c.is_ascii_alphanumeric() => key = c.to_ascii_uppercase().into(),
            (_, [b'f', n @ ..]) => {
                let n: u32 = std::str::from_utf8(n).ok()?.parse().ok()?;
                if !(1..=24).contains(&n) {
                    return None;
                }
                key = 0x6F + n;
            }
            _ => return None,
        }
    }
    (key != 0 && mods != 0).then_some((mods, key))
}

/// Adds a folder to hide, once.
pub fn add_hidden(list: &mut Vec<String>, folder: &str) {
    add_once(list, folder, MAX_HIDE);
}

/// Saves a search, or forgets it if it is saved already.
pub fn toggle_saved(list: &mut Vec<String>, text: &str) {
    let q = text.trim_ascii();
    if list.iter().any(|x| x == q) {
        list.retain(|x| x != q);
    } else {
        add_once(list, q, MAX_SAVED);
    }
}

/// Puts a search at the front of the recent ones.
pub fn note_recent(list: &mut Vec<String>, text: &str) {
    let q = text.trim_ascii();
    if !q.is_empty() {
        list.retain(|x| x != q);
        list.insert(0, q.to_owned());
        list.truncate(MAX_RECENT);
    }
}

fn has_path(list: &[String], path: &str) -> bool {
    let key = lower(path);
    list.iter().any(|x| lower(x) == key)
}

/// Adds a folder to index by itself. A whole drive is none: "Indexed drives" has those.
pub fn add_folder(s: &mut Settings, path: &str) -> bool {
    let p = path.trim_ascii().replace('/', r"\");
    let p = p.trim_end_matches('\\');
    let b = p.as_bytes();
    // `\\.\` and `\\?\` are no servers but ways to devices.
    let far = b.len() > 4 && b.starts_with(br"\\") && b[3..].contains(&b'\\') && b[2] != b'.' && b[2] != b'?' && plain_parts(p, 2);
    let near = b.len() > 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && b[2] == b'\\' && plain_parts(p, 3);
    let fits = (far || near) && s.folders.len() < MAX_FOLDERS && !has_path(&s.folders, p);
    if fits {
        s.folders.push(p.to_owned());
    }
    fits
}

/// Adds a file list to search too. Its folder is trusted as far as the list is, so it has to be a real one: on a drive, or in a
/// shared folder of a server.
pub fn add_list(s: &mut Settings, path: &str) -> bool {
    let b = path.as_bytes();
    let near = b.len() > 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && b[2] == b'\\' && plain_parts(path, 3);
    let far = b.len() > 4 && b.starts_with(br"\\") && b[2] != b'?' && plain_parts(path, 2) && path.split('\\').count() > 4;
    let fits = (near || far) && is_efu(b) && s.lists.len() < MAX_LISTS && !has_path(&s.lists, path);
    if fits {
        s.lists.push(path.to_owned());
    }
    fits
}

/// The number of a drive letter, from 0 for `A:`, if the path starts with one.
pub fn drive_of(path: &str) -> Option<u32> {
    match path.as_bytes() {
        [c, b':', ..] if c.is_ascii_alphabetic() => Some((c.to_ascii_lowercase() - b'a').into()),
        _ => None,
    }
}
