//! What the window and the background threads share.

use crate::settings::Settings;
use crate::win::{Event, Hwnd, post};
use seekling_engine::{self as engine, Hide, Index, Query, Runs};
use seekling_native as native;
use std::io::Result;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, MutexGuard, PoisonError};

/// One indexed drive, a folder that is indexed by itself, or a part of a file list. A drive is labelled with its letter, a folder
/// with its path, and what a list has of one drive with `list_label`.
pub struct Vol {
    pub label: String,
    pub serial: u64,
    pub ix: Index,
    /// Which index thread put it here, and so which one changes it or takes it away.
    pub slow: bool,
    /// A bit for every row in a hidden folder. None at all while no folder is hidden.
    pub cut: Vec<u64>,
    /// The file list it was read from, if it was.
    pub source: String,
}

pub struct Db {
    pub vols: Vec<Vol>,
    /// The folders that are hidden from the results.
    pub hide: Hide,
    /// Goes up when row numbers lose their meaning.
    pub age: u64,
    /// The query on screen, so that only changes that matter refresh it.
    pub watch: Option<Query>,
    pub runs: Runs,
}

impl Db {
    pub fn new(vols: Vec<Vol>) -> Db {
        Db { vols, hide: Hide::new::<String>(&[]), age: 1, watch: None, runs: Runs::default() }
    }

    /// Where each volume's rows start in results.
    pub fn bases(&self) -> Vec<usize> {
        let ends = self.vols.iter().scan(0, |at, v| Some(std::mem::replace(at, *at + v.ix.len())));
        ends.collect()
    }

    /// The volume and row of a result, if results of age `age` still mean what they did.
    pub fn row(&self, found: &Found, i: usize) -> Option<(&Vol, usize)> {
        if self.age != found.age {
            return None;
        }
        let (v, r) = locate(&found.bases, *found.rows.get(i)?);
        self.vols.get(v).map(|v| (v, r))
    }

    /// Whether a row of a result of that age has died since. `id` is a number as in that result.
    pub fn gone(&self, age: u64, bases: &[usize], id: u32) -> bool {
        let (v, r) = locate(bases, id);
        // With another age the number may mean another row by now.
        self.age == age && self.vols.get(v).is_some_and(|v| r < v.ix.len() && v.ix.is_dead(r))
    }

    /// Hides other folders than before. Nothing is scanned or thrown away for it.
    pub fn set_hidden(&mut self, folders: &[String]) {
        self.hide = Hide::new(folders);
        for v in &mut self.vols {
            v.cut = v.ix.hidden(&self.hide);
        }
    }

    /// Takes one thread's volumes away. The other thread may just have put one there under the same letter, when a drive's journal
    /// came or went, and that one stays.
    pub fn drop_vols(&mut self, gone: &[String], slow: bool) {
        self.vols.retain(|v| v.slow != slow || !gone.contains(&v.label));
        self.age += 1;
    }
}

/// The volume and row of a result.
pub fn locate(bases: &[usize], id: u32) -> (usize, usize) {
    let id = id as usize;
    let v = bases.iter().rposition(|&b| b <= id).unwrap_or(0);
    (v, id - bases.get(v).copied().unwrap_or(0))
}

/// An order by dates that only the disk knows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ByDisk {
    Created,
    Accessed,
}

pub struct Ask {
    pub text: String,
    pub filter: usize,
    pub sort: engine::SortBy,
    pub desc: bool,
    pub mine: u64,
    pub own: Vec<(String, String)>,
    pub by: Option<ByDisk>,
    /// Sorts by how often files were opened, and `sort` is by name then.
    pub by_runs: bool,
    /// How many files may be asked about, less only in tests.
    pub most: usize,
}

impl Default for Ask {
    fn default() -> Ask {
        let (text, own) = (String::new(), vec![]);
        Ask { text, filter: 0, sort: engine::SortBy::Name, desc: false, mine: 0, own, by: None, by_runs: false, most: native::MAX_READ }
    }
}

/// The answer to one search. A result is a row number plus the base of its volume.
#[derive(Debug, Default)]
pub struct Found {
    pub age: u64,
    pub mine: u64,
    pub bases: Vec<usize>,
    pub rows: Vec<u32>,
    pub took: std::time::Duration,
    pub error: String,
    /// The same query as before, run again because files changed.
    pub again: bool,
    /// What the names were searched for, and whether capitals count in it.
    pub terms: Vec<(Vec<u8>, bool)>,
}

/// A yes to one scan of one experimental drive, this one and no other. `first`, as ticking the drive gives it, is only for a drive
/// without a saved index.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Yes {
    pub label: String,
    pub serial: u64,
    pub first: bool,
}

/// A row on screen whose other dates are wanted. `screen` is the number of the screenful, because a row is another one after the
/// next search.
pub struct Undated {
    pub screen: u64,
    pub item: usize,
    pub path: String,
    pub source: String,
}

/// When the file in such a row was made and last read.
pub struct Dated {
    pub screen: u64,
    pub item: usize,
    pub dates: (u32, u32),
}

/// What the threads tell each other. Of the pairs, the first is for the thread of the drives with a change journal and the second
/// for the slow one, which has all others.
#[derive(Default)]
pub struct Mail {
    pub ask: Option<Ask>,
    pub found: Option<Found>,
    /// What each index thread is doing, if anything.
    pub notes: [String; 2],
    /// What each says when it is doing nothing, such as that a drive is waiting for F5.
    pub waiting: [String; 2],
    pub files: usize,
    pub visible: bool,
    /// How often each was asked for, so that both threads see every request.
    pub rebuilds: u64,
    pub rescans: u64,
    /// Experimental drives the user agreed to have scanned. The slow thread takes them.
    pub yes: Vec<Yes>,
    /// Goes up when a drive lost its journal and the slow thread has to take it over.
    pub handed: u64,
    /// Goes up when Windows says that a device came or went.
    pub devices: u64,
    /// The drive each index thread is scanning or bringing up to date, if any.
    pub busy: [String; 2],
    /// Every drive there is, left out or not. Asking Windows can hang on a bad one, so only index threads do.
    pub drives: Vec<native::Volume>,
    /// How many index threads have saved what they had and ended.
    pub done: u32,
    pub quit: bool,
    /// Whether to look for a newer version, the day that was last done, and the version found, if it is newer than this one.
    pub updates: bool,
    pub checked: u64,
    pub newer: String,
    /// The drives switched off, and the experimental ones switched on.
    pub skip: Vec<String>,
    pub include: Vec<String>,
    /// Folders to index by themselves, and `.efu` file lists. The slow thread has them.
    pub folders: Vec<String>,
    pub lists: Vec<String>,
    /// The drives without a journal that are watched, so that they stay current while the program runs.
    pub followed: Vec<String>,
    /// What the program itself did to files, for drives that nobody watches: the kind of event and the full path.
    pub told: Vec<engine::Event>,
    /// The search under way asks the disk about files, which takes longer.
    pub reading: bool,
    pub undated: Vec<Undated>,
    pub dated: Vec<Dated>,
}

/// The messages that the threads send to the window.
pub const M_FOUND: u32 = 0x8001;
pub const M_STATUS: u32 = 0x8002;
pub const M_DATES: u32 = 0x800A;
pub const M_NEWS: u32 = 0x800B;

/// What each thread waits for.
pub struct Wires {
    pub find: Event,
    /// Those of the two index threads.
    pub index: [Event; 2],
    pub dates: Event,
    pub news: Event,
}

pub struct Shared {
    db: Mutex<Db>,
    mail: Mutex<Mail>,
    /// The number of the newest search. Any other gives up.
    pub stamp: AtomicU64,
    /// Stops what each index thread has under way.
    pub halt: [AtomicBool; 2],
    pub wires: Wires,
    pub hwnd: Hwnd,
    /// The data folder.
    pub dir: String,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Shared {
    pub fn new(db: Db, mail: Mail, hwnd: Hwnd, dir: &str) -> Result<Shared> {
        let wires = Wires { find: Event::new()?, index: [Event::new()?, Event::new()?], dates: Event::new()?, news: Event::new()? };
        let (db, mail) = (Mutex::new(db), Mutex::new(mail));
        Ok(Shared { db, mail, stamp: AtomicU64::new(0), halt: Default::default(), wires, hwnd, dir: dir.to_owned() })
    }

    /// Whoever holds the mail must not wait for this one.
    pub fn db(&self) -> MutexGuard<'_, Db> {
        lock(&self.db)
    }
    pub fn mail(&self) -> MutexGuard<'_, Mail> {
        lock(&self.mail)
    }

    pub fn post(&self, message: u32) {
        post(self.hwnd, message, 0, 0);
    }

    /// Wakes both index threads.
    pub fn wake(&self) {
        self.wires.index.iter().for_each(Event::set);
    }

    /// Claims `label` for an index thread and lowers its stop, unless the drive is switched off or the program is ending. Under
    /// the same lock as `leave_out` and `quit_all`, so that neither can slip in between.
    pub fn begin(&self, slot: usize, label: &str, foreign: bool) -> bool {
        let mut m = self.mail();
        let has = |list: &[String]| list.iter().any(|x| x == label);
        if m.quit || has(&m.skip) || (foreign && !has(&m.include)) {
            return false;
        }
        self.halt[slot].store(false, Relaxed);
        m.busy[slot] = label.to_owned();
        true
    }

    /// Changes which drives are switched off and on, stops what is under way on one that went, and takes back the yes to scanning
    /// it. Then adds the yes that switched one on.
    pub fn leave_out(&self, skip: &[String], include: &[String], yes: Option<Yes>) {
        let mut m = self.mail();
        let went = m.include.iter().filter(|d| !include.contains(d));
        let off: Vec<String> = skip.iter().chain(went).cloned().collect();
        for (busy, halt) in m.busy.iter().zip(&self.halt) {
            if off.contains(busy) {
                halt.store(true, Relaxed);
            }
        }
        m.yes.retain(|y| !off.contains(&y.label));
        m.yes.extend(yes);
        m.skip = skip.to_vec();
        m.include = include.to_vec();
        drop(m);
        self.wake();
    }

    /// Changes which folders and file lists are indexed, and stops a scan under way of a folder that went.
    pub fn set_extras(&self, s: &Settings) {
        let mut m = self.mail();
        if m.folders.contains(&m.busy[1]) && !s.folders.contains(&m.busy[1]) {
            self.halt[1].store(true, Relaxed);
        }
        m.folders = s.folders.clone();
        m.lists = s.lists.clone();
        drop(m);
        self.wake();
    }

    /// Asks every thread to end, and stops whatever they have under way.
    pub fn quit_all(&self) {
        let mut m = self.mail();
        m.quit = true;
        self.halt.iter().for_each(|h| h.store(true, Relaxed));
        drop(m);
        self.stamp.fetch_add(1, Relaxed);
        let w = &self.wires;
        [&w.find, &w.dates, &w.news].into_iter().for_each(Event::set);
        self.wake();
    }
}
