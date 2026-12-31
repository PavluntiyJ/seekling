//! The threads that keep the indexes current. One has the drives with a change journal, and one scans the others, so that a long
//! scan never delays a journal.

use crate::names::split_path;
use crate::settings::{foreign, wanted};
use crate::shared::*;
use crate::text::NAME;
use seekling_engine::{self as engine, Event, Index, digest, lower};
use seekling_native as native;
use std::fs;
use std::io::Read;
use std::os::windows::io::{AsHandle, BorrowedHandle};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::time::{Duration, Instant};

/// What an index thread remembers about a drive.
#[derive(Default)]
pub struct Watch {
    pub label: String,
    pub serial: u64,
    /// It has a change journal.
    pub live: bool,
    /// It is experimental.
    pub foreign: bool,
    /// A folder, which is looked after like a drive without a journal.
    pub folder: bool,
    /// How many rows changed since the index was saved.
    pub touched: usize,
    /// It is to be scanned.
    pub need: bool,
    /// Its index could not be read back after a scan, and it is left alone until F5.
    pub broken: bool,
    /// Its index could not be made anew, which isn't tried again while the program runs.
    pub untidy: bool,
    /// What watches it, if it has no journal and isn't `blind`.
    pub eye: Option<native::Eye>,
    pub blind: bool,
    /// Something that happened there is unknown. The user is told.
    pub missed: bool,
    /// It went away. It was there since `since`, was looked for `tries` times, and is looked for again at `next`.
    pub lost: bool,
    pub since: Option<Instant>,
    pub tries: u32,
    pub next: Option<Instant>,
    /// How often Windows said nothing about it, and until when it is left alone for that.
    pub silent: u32,
    pub rest: Option<Instant>,
}

impl Watch {
    /// Notes that a drive has its letter but Windows says nothing about it, as with a locked or half ejected one. Asking again at
    /// once would go on for ever, so it rests: 2 seconds, then twice as long each time, up to 64.
    pub fn put_off(&mut self, now: Instant) {
        self.rest = Some(now + Duration::from_secs(2 << self.silent.min(5)));
        self.silent = self.silent.saturating_add(1);
    }

    fn rests(&self) -> bool {
        self.rest.is_some_and(|t| Instant::now() < t)
    }

    /// Notes that a folder or a drive on a server went away. Other drives are left to F5.
    pub fn lose(&mut self, now: Instant) {
        if self.lost || !(self.folder || native::is_far(&self.label)) {
            return;
        }
        // One that was there for an hour is not one that comes and goes.
        if self.since.is_some_and(|t| now.saturating_duration_since(t) > Duration::from_secs(3600)) {
            self.tries = 0;
        }
        self.lost = true;
        self.next = Some(now + pause(self.tries));
    }

    /// Looks for one that went away, when its time has come. One that is back is scanned again, because nobody reported what
    /// happened meanwhile.
    pub fn look_for(&mut self, now: Instant) {
        if !self.lost || self.need || self.broken || self.next.is_some_and(|t| now < t) {
            return;
        }
        self.tries += 1;
        self.next = Some(now + pause(self.tries));
        self.need = native::reachable(&self.label);
    }

    pub fn is_watched(&self) -> bool {
        self.eye.as_ref().is_some_and(native::Eye::is_open)
    }

    /// Starts watching a drive or folder, once. One that can't be watched, or that people may want to eject, is left to F5.
    fn open_eye(&mut self) {
        if self.is_watched() || self.blind || self.live {
            return;
        }
        if native::is_far(&self.label) || self.label.get(..2).is_some_and(native::stays) {
            self.eye = native::watch(&format!("{}\\", self.label));
        }
        self.blind = !self.is_watched();
        let now = Instant::now();
        self.since = Some(now);
        // A server that merely tells nothing about changes is still there.
        if self.blind && !native::reachable(&self.label) {
            self.missed = true;
            self.lose(now);
        }
    }
}

/// How long until a folder or network drive that went away is looked for again: 30 seconds at first, then twice as long each time, up
/// to 32 minutes.
pub fn pause(tries: u32) -> Duration {
    Duration::from_secs(30 << tries.min(6))
}

/// A file list, and its size and date when it was last read.
#[derive(Default)]
pub struct List {
    pub path: String,
    pub stamp: Option<(u64, u64)>,
    pub looked: Option<Instant>,
}

/// How indexing a drive went.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Made {
    Done,
    /// The index could not be saved.
    Unsaved,
    /// The letter has another drive now.
    Swapped,
    /// The drive or folder can't be reached.
    Away,
}

/// Saving again is worth it once replaying the journal would take about a second.
const SAVE_AFTER: usize = 10_000;

/// What to say while drives wait for the user: ones never indexed, ones whose index was lost, or ones where more happened at once
/// than could be followed.
pub fn waiting_note(new: &[&str], broken: &[&str], missed: &[&str], lost: &[&str]) -> String {
    if !broken.is_empty() {
        format!("The index of {} could not be read back. Press F5 to try again.", broken.join(", "))
    } else if !missed.is_empty() {
        format!("Some changes on {} were missed. Press F5 to check.", missed.join(", "))
    } else if !lost.is_empty() {
        format!("{} can't be reached. {NAME} looks again now and then, or press F5.", lost.join(", "))
    } else if !new.is_empty() {
        let (are, them) = if new.len() == 1 { ("is", "it") } else { ("are", "them") };
        format!("{} {are} not indexed yet. Press F5 to scan {them}.", new.join(", "))
    } else {
        String::new()
    }
}

/// Copies of a drive share its serial number, so the letter is part of the name.
pub fn file_of(dir: &str, label: &str, serial: u64) -> String {
    format!("{dir}\\{}-{serial:08x}.sfidx", label.chars().next().unwrap_or('_'))
}

/// Whether the user asked for a scan of a drive. A costly one, which is every experimental one, needs a yes for this very drive:
/// with WinBtrfs each full scan was measured to take kernel memory until Windows restarts. F5 is for drives without a journal, which
/// are never scanned again on their own: see "Drives without a journal" in ARCHITECTURE.md.
pub fn asked(live: bool, costly: bool, rebuild: bool, rescan: bool, agreed: bool) -> bool {
    if costly { agreed } else { rebuild || (rescan && !live) }
}

/// Whether a drive needs a scan although it has a saved index. With a journal the index must have a place in it. Without one its age
/// doesn't matter, but one from before the journal went is made anew, once.
pub fn outdated(live: bool, journal: u64) -> bool {
    live == (journal == 0)
}

/// Whether a drive that turns up is scanned without a word. `saved` is the journal its saved index has a place in, if there is a
/// usable one. An experimental drive waits for a yes.
pub fn unasked(foreign: bool, live: bool, saved: Option<u64>) -> bool {
    !foreign && saved.is_none_or(|journal| outdated(live, journal))
}

/// Whether the rows added to an index have used so much of the room `load` left for them that it should be made anew, before the room
/// is gone and every column doubles. That loses the selection on screen, so it waits longer while somebody can see it.
pub fn crowded(grown: usize, base: usize, visible: bool) -> bool {
    let room = base / 32 + 4096;
    grown >= if visible { room / 8 * 7 } else { room / 2 }
}

/// Saves an index file. Without it everything works, but the next start has to index again.
pub fn write(dir: &str, label: &str, serial: u64, bytes: &[u8]) -> bool {
    native::write_whole(&file_of(dir, label, serial), bytes).is_ok()
}

/// Saves an index and unpacks the saved bytes, so that what stays has no dead rows and only the room `load` leaves. The old one is let
/// go first, or both would be in memory. Also says whether the file was written.
fn settle(dir: &str, label: &str, serial: u64, mut ix: Index) -> (Option<Index>, bool) {
    // `save` would compact too, but with the old columns still held.
    if ix.dead > 0 || ix.base < ix.len() {
        ix = ix.compact();
    }
    let bytes = engine::save(&ix);
    drop(ix);
    let saved = write(dir, label, serial, &bytes);
    (engine::load(&bytes).ok(), saved)
}

/// The saved index of a drive, if there is one and it is this drive's, under the same letter.
pub fn saved_index(dir: &str, label: &str, serial: u64) -> Option<Index> {
    // Version 0.1.0 left the letter out of the name. Renaming replaces what is there, and a newer index must stay.
    let old = format!("{dir}\\{serial:08x}.sfidx");
    let new = file_of(dir, label, serial);
    if Path::new(&old).exists() && !fs::exists(&new).unwrap_or(true) {
        // An old index that can't be taken over is made anew.
        fs::rename(&old, &new).ok()?;
    }
    let ix = native::with_mapped(&new, engine::load).ok()?.ok()?;
    let root = ix.root();
    (ix.serial == serial && root != engine::NONE && ix.name(root as usize) == label.as_bytes()).then_some(ix)
}

/// The number that stands for a folder in the name of its index file.
pub fn folder_serial(path: &str) -> u64 {
    digest(lower(path).as_bytes(), 0)
}

/// The folders that need an index of their own: not those on a drive that has one, or inside another of them.
pub fn uncovered(folders: &[String], all: &[native::Volume], skip: &[String], include: &[String]) -> Vec<String> {
    let inside = |low: &str, top: &str| low.strip_prefix(&lower(top)).is_some_and(|rest| rest.starts_with('\\'));
    let alone = |f: &&String| {
        let low = lower(f);
        !all.iter().any(|v| inside(&low, &v.label) && wanted(&v.fs, &v.label, skip, include)) && !folders.iter().any(|o| inside(&low, o))
    };
    folders.iter().filter(alone).cloned().collect()
}

fn list_label(path: &str, root: &str) -> String {
    format!("{path}|{root}")
}

/// Takes the events of one drive out of the list, with paths as the drive itself would report them.
pub fn own_events(told: &mut Vec<Event>, label: &str) -> Vec<Event> {
    let mut out = Vec::new();
    told.retain(|e| match e.path.strip_prefix(label).and_then(|rest| rest.strip_prefix('\\')) {
        Some(rest) if !rest.is_empty() => {
            out.push(Event { kind: e.kind, path: rest.to_owned() });
            false
        }
        _ => true,
    });
    out
}

/// The orders an index thread finds when it looks.
struct Orders {
    visible: bool,
    rebuild: bool,
    rescan: bool,
    /// The other thread handed a drive over, or Windows said that one came or went.
    news: bool,
    skip: Vec<String>,
    include: Vec<String>,
    yes: Vec<Yes>,
    folders: Vec<String>,
    lists: Vec<String>,
}

/// One of the two index threads.
#[derive(Clone, Copy)]
pub struct Indexer<'a> {
    pub s: &'a Shared,
    pub slow: bool,
}

impl Indexer<'_> {
    fn slot(self) -> usize {
        self.slow.into()
    }
    fn stop(&self) -> &AtomicBool {
        &self.s.halt[self.slot()]
    }
    fn stopped(self) -> bool {
        self.stop().load(Relaxed)
    }

    pub fn say(self, text: &str) {
        let mut m = self.s.mail();
        let i = self.slot();
        // With nothing to say, what waits for the user stays.
        m.notes[i] = if text.is_empty() { m.waiting[i].clone() } else { text.to_owned() };
        drop(m);
        self.s.post(M_STATUS);
    }

    /// Notes which of a thread's drives wait for the user. The next `say` with nothing else to tell shows it.
    pub fn remind(self, drives: &[Watch]) {
        let (mut new, mut broken, mut missed, mut lost) = (vec![], vec![], vec![], vec![]);
        for d in drives {
            let label = d.label.as_str();
            if d.broken {
                broken.push(label);
            } else if d.need {
            } else if d.lost {
                lost.push(label);
            } else if d.missed {
                missed.push(label);
            } else if d.foreign && !self.known(label) {
                new.push(label);
            }
        }
        self.s.mail().waiting[self.slot()] = waiting_note(&new, &broken, &missed, &lost);
    }

    /// Whether there is an index under this label, whichever thread has it.
    fn known(self, label: &str) -> bool {
        self.s.db().vols.iter().any(|v| v.label == label)
    }

    fn count(self) {
        let n = self.s.db().vols.iter().map(|v| v.ix.live()).sum();
        self.s.mail().files = n;
    }

    /// Runs the search on screen again.
    fn search_again(self) {
        self.s.wires.find.set();
    }

    fn orders(self, seen: &mut [u64; 4]) -> Option<Orders> {
        let mut m = self.s.mail();
        if m.quit {
            return None;
        }
        let now = [m.rebuilds, m.rescans, if self.slow { m.handed } else { 0 }, m.devices];
        let was = std::mem::replace(seen, now);
        let slow_only = |list: &Vec<String>| if self.slow { list.clone() } else { vec![] };
        Some(Orders {
            visible: m.visible,
            rebuild: now[0] != was[0],
            rescan: now[1] != was[1],
            news: now[2..] != was[2..],
            skip: m.skip.clone(),
            include: m.include.clone(),
            folders: slow_only(&m.folders),
            lists: slow_only(&m.lists),
            // The yes to a scan is taken together with the lists, so that the drive it is for is in them.
            yes: if self.slow { std::mem::take(&mut m.yes) } else { vec![] },
        })
    }

    /// Runs `f` for a drive, unless it is switched off, and says so meanwhile.
    fn with_drive<T>(self, d: &mut Watch, f: impl FnOnce(&mut Watch) -> T) -> Option<T> {
        if !self.s.begin(self.slot(), &d.label, d.foreign) {
            return None;
        }
        let done = f(d);
        self.s.mail().busy[self.slot()].clear();
        Some(done)
    }

    /// Loads, builds and updates indexes until told to quit.
    pub fn run(self) {
        let mut drives: Vec<Watch> = Vec::new();
        let mut lists: Vec<List> = Vec::new();
        let (mut skip, mut include, mut folders) = (vec![], vec![], vec![]);
        // Nothing is known yet, or a drive turned out to be another one than it was.
        let mut fresh = true;
        let (mut mask, mut seen) = (0, [0; 4]);
        while let Some(o) = self.orders(&mut seen) {
            let now_mask = native::drives();
            // Another stick under the same letter leaves the mask as it was.
            let lists_changed = skip != o.skip || include != o.include || folders != o.folders;
            let changed =
                std::mem::take(&mut fresh) || o.news || o.rebuild || o.rescan || !o.yes.is_empty() || now_mask != mask || lists_changed;
            if changed {
                mask = now_mask;
                (skip, include) = (o.skip, o.include);
                let all = native::volumes();
                self.sync_drives(&all, &skip, &include, &mut drives);
                if self.slow {
                    let before = std::mem::replace(&mut folders, o.folders);
                    self.sync_folders(&uncovered(&folders, &all, &skip, &include), &folders, &before, &mut drives);
                }
                // Whatever changed may be what a silent drive waited for.
                drives.iter_mut().for_each(|d| d.rest = None);
            }
            self.mark(&mut drives, o.rebuild, o.rescan, &o.yes);
            if changed {
                self.remind(&drives);
                self.say("");
            }
            for d in &mut drives {
                if d.need || !d.live || d.broken || d.rests() {
                    continue;
                }
                self.with_drive(d, |d| {
                    self.poll(o.visible, d);
                    if !d.need && !d.untidy {
                        self.tidy(o.visible, d);
                    }
                });
            }
            if self.slow {
                self.watch_all(o.visible, &mut drives);
            } else {
                self.hand_over(&mut drives);
            }
            for i in 0..drives.len() {
                if !drives[i].need || drives[i].rests() {
                    continue;
                }
                let made = self.with_drive(&mut drives[i], |d| {
                    self.say(&format!("Indexing {}…", d.label));
                    self.make(d)
                });
                let Some(made) = made else { continue };
                fresh |= made == Made::Swapped;
                self.count();
                self.remind(&drives);
                let label = &drives[i].label;
                self.say(&match made {
                    Made::Unsaved => format!("The index of {label} could not be saved"),
                    Made::Away => format!("{label} could not be reached"),
                    Made::Done | Made::Swapped => String::new(),
                });
            }
            let wake = &self.s.wires.index[self.slot()];
            if self.slow {
                self.sync_lists(&o.lists, &mut lists);
                let open = drives.iter().filter(|d| !d.need && !d.broken);
                let eyes: Vec<BorrowedHandle> = open.filter_map(|d| d.eye.as_ref()?.event()).collect();
                // One change seldom comes alone, so what follows it is gathered for a moment.
                if native::wait_for(wake.as_handle(), &eyes, 5000) {
                    wake.wait(if o.visible { 250 } else { 1500 });
                }
            } else {
                wake.wait(if o.visible { 400 } else { 2000 });
            }
        }
        drives.iter_mut().for_each(|d| self.let_go(d));
        self.s.mail().done += 1;
    }

    /// One round of the drives without a journal.
    fn watch_all(self, visible: bool, drives: &mut [Watch]) {
        let had = drives.iter().any(|d| d.missed);
        let mut now = false;
        for d in drives.iter_mut().filter(|d| !d.need && !d.broken) {
            self.with_drive(d, |d| {
                self.follow(visible, d);
                if !d.untidy {
                    self.tidy(visible, d);
                }
            });
            now |= d.missed;
        }
        // For the settings menu.
        self.s.mail().followed = drives.iter().filter(|d| d.is_watched()).map(|d| d.label.clone()).collect();
        if now && !had {
            self.remind(drives);
            self.say("");
        }
        let now = Instant::now();
        drives.iter_mut().for_each(|d| d.look_for(now));
    }

    /// The last thing done for a drive: ends the watching and saves the index if that is worth it. A journal has the changes of its
    /// drive at the next start too, but what was seen of any other drive would be lost.
    fn let_go(self, d: &mut Watch) {
        d.eye = None;
        if d.touched > if self.slow { 0 } else { SAVE_AFTER } {
            let bytes = {
                let x = self.s.db();
                x.vols.iter().find(|v| v.serial == d.serial && v.label == d.label).map(|v| engine::save(&v.ix))
            };
            // At exit there is nobody left to tell; the old file and the journal still make a good start.
            if let Some(bytes) = bytes {
                write(&self.s.dir, &d.label, d.serial, &bytes);
            }
        }
        d.touched = 0;
    }

    /// Marks the drives to scan because the user asked.
    pub fn mark(self, drives: &mut [Watch], rebuild: bool, rescan: bool, yes: &[Yes]) {
        for d in drives {
            let ours = |y: &&Yes| y.label == d.label && y.serial == d.serial;
            let agreed = yes.iter().filter(ours).any(|y| !(y.first && self.known(&d.label)));
            // F5 also tries a lost index again, journal or not.
            if asked(d.live && !d.broken, d.foreign, rebuild, rescan, agreed) {
                d.need = true;
                d.tries = 0;
            }
        }
    }

    /// Makes a drive's index anew once it is crowded. Only the drive's own thread changes an index, so what is copied here is still what
    /// is published when the new one is ready. The lock is held only to copy and to publish: the window takes it while painting.
    pub fn tidy(self, visible: bool, d: &mut Watch) {
        let copy = {
            let x = self.s.db();
            let full = |v: &&Vol| v.label == d.label && v.slow == self.slow && crowded(v.ix.len() - v.ix.base, v.ix.base, visible);
            x.vols.iter().find(full).map(|v| v.ix.clone())
        };
        let Some(ix) = copy else { return };
        let (fresh, saved) = settle(&self.s.dir, &d.label, d.serial, ix);
        // Without a new one the old one goes on as it is, and is not tried every round.
        let Some(fresh) = fresh else {
            d.untidy = true;
            return;
        };
        let mut x = self.s.db();
        let x = &mut *x;
        if let Some(v) = x.vols.iter_mut().find(|v| v.label == d.label && v.slow == self.slow) {
            v.ix = fresh;
            v.cut = v.ix.hidden(&x.hide);
            x.age += 1;
        }
        if saved {
            d.touched = 0;
        }
        self.search_again();
    }

    /// Takes away the drives or folders that are no longer in `now`. Their files stay.
    fn drop_gone(self, drives: &mut Vec<Watch>, gone: impl Fn(&Watch) -> bool) {
        let mut labels = Vec::new();
        for d in drives.iter_mut().filter(|d| gone(d)) {
            self.let_go(d);
            labels.push(d.label.clone());
        }
        if labels.is_empty() {
            return;
        }
        drives.retain(|d| !labels.contains(&d.label));
        self.s.db().drop_vols(&labels, self.slow);
        self.count();
        self.search_again();
    }

    /// Adds drives that appeared and drops those that went or were switched off; their files stay. Known drives load from their files.
    /// `all` is every drive there is, as just listed.
    pub fn sync_drives(self, all: &[native::Volume], skip: &[String], include: &[String], drives: &mut Vec<Watch>) {
        self.s.mail().drives = all.to_vec();
        let ours = |v: &&native::Volume| wanted(&v.fs, &v.label, skip, include) && v.live != self.slow;
        let now: Vec<&native::Volume> = all.iter().filter(ours).collect();
        self.drop_gone(drives, |d| !d.folder && !now.iter().any(|v| v.serial == d.serial && v.label == d.label));
        for v in now {
            if drives.iter().any(|d| d.label == v.label) {
                continue;
            }
            self.say(&format!("Loading {}…", v.label));
            let foreign = foreign(&v.fs);
            let saved = saved_index(&self.s.dir, &v.label, v.serial);
            let need = unasked(foreign, v.live, saved.as_ref().map(|ix| ix.journal));
            if let Some(ix) = saved {
                self.publish(&v.label, v.serial, ix);
            }
            drives.push(Watch { label: v.label.clone(), serial: v.serial, live: v.live, foreign, need, ..Watch::default() });
            self.count();
        }
    }

    /// Adds and drops folders like `sync_drives` does with drives. What a folder had while the program was not running is anybody's guess,
    /// so each is scanned once, with the saved index in use until then. `asked` are all in the settings and `before` those that were: the
    /// saved index of one that the user took out is deleted.
    pub fn sync_folders(self, now: &[String], asked: &[String], before: &[String], drives: &mut Vec<Watch>) {
        self.drop_gone(drives, |d| d.folder && !now.contains(&d.label));
        for f in before.iter().filter(|f| !asked.contains(f)) {
            // A file that is not there, or stays, does no harm.
            let _ = fs::remove_file(file_of(&self.s.dir, f, folder_serial(f)));
        }
        for f in now {
            if drives.iter().any(|d| d.label == *f) {
                continue;
            }
            let serial = folder_serial(f);
            if let Some(ix) = saved_index(&self.s.dir, f, serial) {
                self.publish(f, serial, ix);
            }
            drives.push(Watch { label: f.clone(), serial, need: true, folder: true, ..Watch::default() });
            self.count();
        }
    }

    /// Reads file lists that are new or have changed, and drops those that went from the settings. One that can't be read keeps what it had.
    pub fn sync_lists(self, now: &[String], lists: &mut Vec<List>) {
        let had = lists.len();
        lists.retain(|l| now.contains(&l.path));
        if lists.len() != had {
            let mut d = self.s.db();
            d.vols.retain(|v| v.source.is_empty() || now.contains(&v.source));
            d.age += 1;
            drop(d);
            self.count();
            self.search_again();
        }
        for p in now {
            if !lists.iter().any(|l| l.path == *p) {
                lists.push(List { path: p.clone(), ..List::default() });
            }
        }
        for l in lists {
            // The thread can come by many times a second.
            if l.looked.is_some_and(|t| t.elapsed() < Duration::from_secs(4)) {
                continue;
            }
            l.looked = Some(Instant::now());
            let Some(stamp) = native::file_stamp(&l.path) else {
                if l.stamp.is_none() {
                    self.say(&format!("{} could not be reached", l.path));
                }
                continue;
            };
            // Noted before it is read, so that a bad one is not read over and over, and a change meanwhile is seen.
            if l.stamp.replace(stamp) == Some(stamp) {
                continue;
            }
            self.say(&format!("Loading {}…", l.path));
            let fine = self.read_list(&l.path, stamp.0);
            self.count();
            self.say(&if fine { String::new() } else { format!("{} is not a file list, or could not be read", l.path) });
        }
    }

    /// All of a list. It can have grown since its `size` was asked, and a server can be slow, so quitting ends it.
    fn read_file(self, path: &str, size: usize) -> Option<Vec<u8>> {
        let mut file = fs::File::open(path).ok()?;
        let mut raw = Vec::with_capacity(size + 1);
        while raw.len() <= engine::EFU_MAX_FILE {
            if self.stopped() {
                return None;
            }
            if (&mut file).take((engine::EFU_MAX_FILE + 1 - raw.len()).min(4_194_304) as u64).read_to_end(&mut raw).ok()? == 0 {
                return Some(raw);
            }
        }
        None
    }

    fn read_list(self, path: &str, size: u64) -> bool {
        if size > engine::EFU_MAX_FILE as u64 {
            return false;
        }
        let Some(raw) = self.read_file(path, size as usize) else { return false };
        let Some(parts) = engine::read_efu(&raw, split_path(path).0) else { return false };
        let mut d = self.s.db();
        d.vols.retain(|v| v.source != path);
        for (root, ix) in parts {
            let cut = ix.hidden(&d.hide);
            d.vols.push(Vol { label: list_label(path, &root), serial: 0, ix, slow: true, cut, source: path.to_owned() });
        }
        d.age += 1;
        drop(d);
        self.search_again();
        true
    }

    /// Puts an index in place of the volume's old one.
    pub fn publish(self, label: &str, serial: u64, ix: Index) {
        let mut d = self.s.db();
        let cut = ix.hidden(&d.hide);
        d.vols.retain(|x| x.label != label);
        d.vols.push(Vol { label: label.to_owned(), serial, ix, slow: self.slow, cut, source: String::new() });
        d.vols.sort_by(|a, b| a.label.cmp(&b.label));
        d.age += 1;
        drop(d);
        self.search_again();
    }

    /// Gives drives whose journal is gone to the slow thread, which scans them once more and then only on F5.
    fn hand_over(self, drives: &mut Vec<Watch>) {
        let mut gone = Vec::new();
        for d in drives.iter_mut().filter(|d| d.need || !d.live) {
            let Some(v) = native::volume(&d.label) else { continue };
            if !v.live {
                gone.push(d.label.clone());
            } else if !d.live {
                // The journal was away only while the drive was scanned. No timer would notice that it is back.
                d.live = true;
                d.need = true;
            }
        }
        if gone.is_empty() {
            return;
        }
        drives.retain(|d| !gone.contains(&d.label));
        self.s.db().drop_vols(&gone, self.slow);
        self.s.mail().handed += 1;
        self.s.wires.index[1].set();
    }

    /// Indexes a drive or folder from scratch, saves the result, then shows it.
    pub fn make(self, d: &mut Watch) -> Made {
        d.need = false;
        if d.folder {
            return self.make_folder(d);
        }
        let Some(v) = native::volume(&d.label) else {
            // Nothing else would try again, so a drive that has no index yet stays on the list.
            d.need = !self.known(&d.label);
            d.put_off(Instant::now());
            return Made::Done;
        };
        d.silent = 0;
        if v.serial != d.serial {
            d.need = true;
            return Made::Swapped;
        }
        // Before the scan, so that what changes meanwhile is not missed.
        if self.slow {
            (d.blind, d.missed, d.lost) = (false, false, false);
            d.open_eye();
        }
        let (ix, _) = native::build(&v, self.stop());
        if self.stopped() {
            // Switched off while it ran, or quitting. A drive ticked again at once is still indexed, but an experimental one waits for
            // another yes.
            d.need = !d.foreign;
            return Made::Done;
        }
        // A server that went away in the middle leaves half an index. The old one, if any, is better.
        if v.net && !native::reachable(&v.label) {
            return away(d);
        }
        if ix.journal == 0 {
            d.live = false;
        }
        self.finish(d, ix)
    }

    /// Indexes a folder from scratch. One that can't be reached keeps the index it had.
    fn make_folder(self, d: &mut Watch) -> Made {
        d.lost = false;
        if !native::reachable(&d.label) {
            return away(d);
        }
        (d.blind, d.missed) = (false, false);
        d.open_eye();
        let (rows, _) = native::scan(&format!("{}\\", d.label), &d.label, false, self.stop());
        if self.stopped() {
            d.need = true;
            return Made::Done;
        }
        if !native::reachable(&d.label) {
            return away(d);
        }
        let mut ix = rows.finish();
        ix.serial = d.serial;
        self.finish(d, ix)
    }

    fn finish(self, d: &mut Watch, ix: Index) -> Made {
        d.touched = 0;
        let (fresh, saved) = settle(&self.s.dir, &d.label, d.serial, ix);
        // Scanning again would not help, and it would go on for ever.
        d.broken = fresh.is_none();
        d.untidy = false;
        if let Some(ix) = fresh {
            self.publish(&d.label, d.serial, ix);
        }
        if saved { Made::Done } else { Made::Unsaved }
    }

    /// Applies what the drive's change journal has, looking files up without holding the lock.
    fn poll(self, visible: bool, d: &mut Watch) {
        let Some(h) = native::open_journal(&d.label) else {
            d.need = true;
            return;
        };
        let mut any = false;
        loop {
            let place = {
                let x = self.s.db();
                x.vols.iter().find(|v| v.label == d.label && v.slow == self.slow).map(|v| (v.ix.journal, v.ix.next_usn))
            };
            let (id, from) = place.unwrap_or_default();
            match native::changes(&h, id, from) {
                native::Changes::None => break,
                native::Changes::Lost => {
                    d.need = true;
                    break;
                }
                native::Changes::Some { recs, next } => {
                    let news = native::look(&h, &recs, self.stop());
                    // What was looked up so far is not all, so it can't be used.
                    if self.stopped() {
                        return;
                    }
                    any |= self.update(d, |ix| {
                        ix.next_usn = next;
                        ix.apply(&news)
                    });
                }
            }
        }
        if any && visible {
            self.refresh();
        }
    }

    /// Runs the search on screen again, because files changed that can be in it.
    fn refresh(self) {
        self.count();
        self.search_again();
        self.s.post(M_STATUS);
    }

    /// Changes the index of a drive with `f`, which returns the rows it changed. Says whether that can affect the results on screen. What
    /// happens in hidden folders can't.
    pub fn update(self, d: &mut Watch, f: impl FnOnce(&mut Index) -> Vec<u32>) -> bool {
        let mut x = self.s.db();
        let x = &mut *x;
        let Some(v) = x.vols.iter_mut().find(|v| v.label == d.label && v.slow == self.slow) else { return false };
        let mut rows = f(&mut v.ix);
        d.touched += rows.len();
        v.ix.hidden_again(&x.hide, &mut v.cut, &rows);
        rows.retain(|&r| !engine::is_hidden(&v.cut, r as usize));
        x.watch.as_ref().is_some_and(|q| engine::any_match(&v.ix, q, &rows))
    }

    /// Applies what was seen on a drive without a journal. Files are looked up without holding the lock.
    pub fn follow(self, visible: bool, d: &mut Watch) {
        // A drive that was never scanned has nothing to keep current.
        if !self.s.db().vols.iter().any(|v| v.label == d.label && v.slow) {
            // Reports that nobody fetches would wake the thread over and over.
            d.eye = None;
            return;
        }
        d.open_eye();
        let mut events = own_events(&mut self.s.mail().told, &d.label);
        if let Some(eye) = d.eye.as_mut().filter(|e| e.is_open()) {
            // Watching has them all, the program's own too.
            let seen = eye.look();
            events = seen.events;
            d.missed |= seen.missed || seen.over;
            if seen.over {
                d.blind = true;
                d.lose(Instant::now());
            }
        }
        if events.is_empty() {
            return;
        }
        let t = engine::trace(&events);
        let root = format!("{}\\", d.label);
        let facts = native::facts(&root, &t.touched, self.stop());
        // Halfway through nothing more is known, and nobody will report it again.
        if self.stopped() {
            d.missed = true;
            return;
        }
        let mut fresh = Vec::new();
        let mut any = self.update(d, |ix| {
            let mut rows = ix.move_folders(&t.moves);
            let (more, news) = ix.settle_paths(&t.touched, &facts);
            rows.extend(more);
            fresh = news;
            rows
        });
        for p in fresh {
            let (found, _) = native::scan(&format!("{root}{p}"), &d.label, false, self.stop());
            if self.stopped() {
                d.missed = true;
                break;
            }
            any |= self.update(d, |ix| ix.graft(&p, &found));
        }
        if any && visible {
            self.refresh();
        }
    }
}

/// Notes that what was to be indexed can't be reached.
fn away(d: &mut Watch) -> Made {
    d.missed = true;
    d.lose(Instant::now());
    Made::Away
}
