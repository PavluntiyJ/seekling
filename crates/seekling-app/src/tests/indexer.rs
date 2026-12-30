use super::*;
use crate::indexer::*;
use crate::settings::Settings;
use crate::shared::Yes;
use seekling_engine::{self as engine, Change, Event, Row};
use seekling_native::{NETWORK, Volume, parse};
use std::fs;
use std::path::Path;
use std::time::{Duration, Instant};

fn drive(label: &str, serial: u64) -> Watch {
    Watch { label: label.to_owned(), serial, ..Watch::default() }
}
fn far_drive(label: &str, fs: &str, serial: u64) -> Volume {
    Volume { label: label.to_owned(), fs: fs.to_owned(), serial, ntfs: false, live: false, net: false }
}
fn slow(s: &Shared) -> Indexer<'_> {
    Indexer { s, slow: true }
}
fn there(path: &str) -> bool {
    Path::new(path).exists()
}

#[test]
fn a_drive_without_a_journal_is_scanned_only_when_asked() {
    // F5 leaves drives with a journal alone; a rebuild doesn't.
    for (live, rebuild, rescan, scans) in [
        (false, false, false, false),
        (false, false, true, true),
        (false, true, false, true),
        (true, false, false, false),
        (true, false, true, false),
        (true, true, false, true),
    ] {
        assert_eq!(asked(live, false, rebuild, rescan, false), scans);
        // An experimental one waits for a yes.
        assert!(!asked(live, true, rebuild, rescan, false) && asked(live, true, rebuild, rescan, true));
    }
}

#[test]
fn a_yes_scans_the_drive_it_names_and_no_other() {
    let s = shared(vec![]);
    let mut drives = vec![drive("F:", 2), drive("G:", 3), drive("E:", 4)];
    (drives[0].foreign, drives[1].foreign) = (true, true);
    let yes = |serial, first| [Yes { label: "F:".into(), serial, first }];
    let mut mark = |rebuild, rescan, yes: &[Yes]| {
        slow(&s).mark(&mut drives, rebuild, rescan, yes);
        let need = [0, 1, 2].map(|i| drives[i].need);
        drives.iter_mut().for_each(|d| d.need = false);
        need
    };
    // F5 and a rebuild by themselves reach only the drive Windows reads itself.
    assert_eq!(mark(true, true, &[]), [false, false, true]);
    // The same letter with another stick in it is another drive.
    assert_eq!(mark(false, false, &yes(9, true)), [false; 3]);
    assert_eq!(mark(false, false, &yes(2, true)), [true, false, false]);
    // Ticking a drive whose saved index was loaded scans nothing. A yes to F5 does.
    s.db().vols.push(volume("F:", 2, 1));
    assert_eq!(mark(false, false, &yes(2, true)), [false; 3]);
    assert_eq!(mark(false, true, &yes(2, false)), [true, false, true]);
}

#[test]
fn a_switched_off_drive_keeps_its_index_which_is_used_again_without_a_scan() {
    let t = Temp::new();
    let dir = t.path();
    let mut ix = volume("Q:", 77, 40).ix;
    ix.serial = 77;
    assert!(write(&dir, "Q:", 77, &engine::save(&ix)));
    let s = shared_in(&dir, vec![]);
    let all = [far_drive("Q:", "Btrfs", 77)];
    let (on, mut drives) = (strings(&["Q:"]), vec![]);
    // Off until switched on: not even the saved index is loaded. The window's list still has the drive.
    slow(&s).sync_drives(&all, &[], &[], &mut drives);
    assert!(drives.is_empty() && s.db().vols.is_empty() && s.mail().drives.len() == 1);
    slow(&s).sync_drives(&all, &[], &on, &mut drives);
    assert!(drives.len() == 1 && !drives[0].need && s.db().vols[0].ix.live() == 41 && s.mail().files == 41);
    slow(&s).sync_drives(&all, &[], &[], &mut drives);
    // The status bar no longer counts its files.
    assert!(drives.is_empty() && s.db().vols.is_empty() && there(&file_of(&dir, "Q:", 77)) && s.mail().files == 0);
    slow(&s).sync_drives(&all, &[], &on, &mut drives);
    assert!(drives.len() == 1 && !drives[0].need && s.db().vols.len() == 1);
    // Without a saved index it waits for a yes, where one Windows reads itself is scanned at once.
    let other = [far_drive("Q:", "Btrfs", 78), far_drive("R:", "exFAT", 5)];
    slow(&s).sync_drives(&other, &[], &on, &mut drives);
    assert!(drives.len() == 2 && drives[0].serial == 78 && !drives[0].need && drives[1].need && s.db().vols.is_empty());
}

#[test]
fn which_saved_indexes_are_good_enough() {
    assert!(!outdated(false, 0) && !outdated(true, 7));
    // The journal went or came since the index was made.
    assert!(outdated(false, 7) && outdated(true, 0));
}

#[test]
fn a_saved_index_is_used_only_for_its_own_drive() {
    let t = Temp::new();
    let dir = t.path();
    let live = |label, serial| saved_index(&dir, label, serial).map(|ix| ix.live());
    assert_eq!(live("Q:", 77), None);
    let mut ix = volume("Q:", 77, 40).ix;
    ix.serial = 77;
    let mut bytes = engine::save(&ix);
    assert!(write(&dir, "Q:", 77, &bytes));
    assert_eq!(live("Q:", 77), Some(41));
    // The name that 0.1.0 used is taken over.
    fs::rename(file_of(&dir, "Q:", 77), format!("{dir}\\0000004d.sfidx")).unwrap();
    assert!(live("Q:", 77).is_some() && there(&file_of(&dir, "Q:", 77)));
    // Files of another drive, or from another letter, under this drive's name.
    assert!(write(&dir, "Q:", 78, &bytes) && write(&dir, "R:", 77, &bytes));
    assert_eq!((live("Q:", 78), live("R:", 77)), (None, None));
    let half = bytes.len() / 2;
    bytes[half] ^= 1;
    assert!(write(&dir, "Q:", 77, &bytes));
    assert_eq!(live("Q:", 77), None);
}

#[test]
fn a_newer_index_is_not_replaced_by_the_one_an_old_version_left() {
    let t = Temp::new();
    let dir = t.path();
    let saved = |n| {
        let mut ix = volume("Q:", 77, n).ix;
        ix.serial = 77;
        engine::save(&ix)
    };
    assert!(write(&dir, "Q:", 77, &saved(40)));
    fs::write(format!("{dir}\\0000004d.sfidx"), saved(20)).unwrap();
    assert_eq!(saved_index(&dir, "Q:", 77).unwrap().live(), 41);
}

#[test]
fn an_experimental_drive_is_not_scanned_just_because_it_turns_up() {
    // No saved index, one from a journal that is gone, or a good one: never without a yes.
    assert!(![None, Some(7), Some(0)].into_iter().any(|saved| unasked(true, false, saved)));
    // Any other drive is scanned when it has nothing usable.
    assert!(unasked(false, false, None) && unasked(false, true, None) && unasked(false, true, Some(0)) && unasked(false, false, Some(7)));
    assert!(!unasked(false, false, Some(0)) && !unasked(false, true, Some(7)));
}

#[test]
fn the_note_about_a_drive_that_waits_stays_until_it_is_dealt_with() {
    let s = shared(vec![volume("C:", 1, 3)]);
    let mut drives = vec![drive("F:", 2), drive("E:", 3)];
    drives[0].foreign = true;
    let say = |text: &str| {
        slow(&s).say(text);
        s.mail().notes[1].clone()
    };
    slow(&s).remind(&drives);
    assert_eq!(say(""), "F: is not indexed yet. Press F5 to scan it.");
    assert_eq!(say("Indexing E:…"), "Indexing E:…");
    assert_eq!(say(""), "F: is not indexed yet. Press F5 to scan it.");
    // Asked for and about to be scanned, then indexed.
    drives[0].need = true;
    slow(&s).remind(&drives);
    assert_eq!(say(""), "");
    drives[0].need = false;
    s.db().vols.push(volume("F:", 2, 1));
    slow(&s).remind(&drives);
    assert_eq!(say(""), "");
    // One whose index was lost says so, experimental or not.
    drives[1].broken = true;
    slow(&s).remind(&drives);
    assert_eq!(say(""), "The index of E: could not be read back. Press F5 to try again.");
    assert_eq!(waiting_note(&["F:", "G:"], &[], &[], &[]), "F:, G: are not indexed yet. Press F5 to scan them.");
    assert!(waiting_note(&["E:"], &[], &[], &[r"\\srv\s"]).starts_with(r"\\srv\s can't be reached"));
}

/// Whether each thread was told to stop.
fn halted(s: &Shared) -> [bool; 2] {
    [0, 1].map(|i| s.halt[i].load(Relaxed))
}

#[test]
fn switching_a_drive_off_stops_only_what_is_under_way_on_it() {
    let s = shared(vec![]);
    s.mail().skip = strings(&["E:"]);
    s.halt.iter().for_each(|h| h.store(true, Relaxed));
    assert!(s.begin(0, "C:", false) && s.begin(1, "D:", false));
    assert_eq!((halted(&s), s.mail().busy.join(" ")), ([false, false], "C: D:".into()));
    s.leave_out(&strings(&["E:", "D:"]), &[], None);
    assert_eq!((halted(&s), s.mail().skip.join(" ")), ([false, true], "E: D:".into()));
    // A drive that is left out is not started, so the stop stays up until another one is.
    assert!(!s.begin(1, "D:", false) && halted(&s)[1]);
    // Ticked again, and unticked while the other thread has it.
    s.leave_out(&strings(&["C:"]), &[], None);
    assert!(halted(&s)[0] && s.begin(1, "D:", false));
    assert_eq!(halted(&s), [true, false]);
    s.halt[0].store(false, Relaxed);
    s.quit_all();
    assert!(s.mail().quit && !s.begin(1, "D:", false));
    assert_eq!(halted(&s), [true, true]);
}

#[test]
fn an_experimental_drive_that_is_unticked_is_stopped_and_its_yes_taken_back() {
    let s = shared(vec![]);
    let yes = |label: &str| Yes { label: label.to_owned(), serial: 2, first: false };
    s.halt[1].store(true, Relaxed);
    // Not switched on, so not started.
    assert!(!s.begin(1, "F:", true) && halted(&s)[1]);
    s.leave_out(&[], &strings(&["F:", "G:"]), Some(yes("F:")));
    assert!(s.begin(1, "F:", true) && !halted(&s)[1]);
    s.mail().yes.push(yes("G:"));
    // Unticking takes it out of `include`, not into `skip`.
    s.leave_out(&[], &strings(&["G:"]), None);
    assert_eq!((halted(&s), &s.mail().yes[..]), ([false, true], &[yes("G:")][..]));
    assert!(!s.begin(1, "F:", true));
}

#[test]
fn taking_a_folder_out_stops_its_scan_and_no_other() {
    let s = shared(vec![]);
    s.mail().folders = strings(&[r"D:\a", r"D:\b"]);
    s.mail().busy[1] = r"D:\a".into();
    s.set_extras(&Settings { folders: strings(&[r"D:\a"]), lists: strings(&[r"C:\x.efu"]), ..Settings::default() });
    assert!(!halted(&s)[1] && s.mail().lists.len() == 1);
    s.set_extras(&Settings::default());
    assert!(halted(&s)[1] && s.mail().folders.is_empty());
}

#[test]
fn a_thread_takes_away_only_the_drives_it_put_there() {
    let mut d = Db::new(vec![volume("C:", 2, 1), Vol { slow: true, ..volume("D:", 1, 1) }]);
    // The journal drives' thread lost D:, but the other thread's index of it is already there.
    d.drop_vols(&strings(&["D:"]), false);
    assert_eq!((d.vols.len(), d.age), (2, 2));
    d.drop_vols(&strings(&["C:", "D:"]), true);
    assert!(d.vols.len() == 1 && d.vols[0].label == "C:");
    d.drop_vols(&strings(&["C:"]), false);
    assert!(d.vols.is_empty());
}

#[test]
fn an_index_is_made_anew_before_its_columns_double() {
    // Room for base / 32 + 4096 rows: half of it when hidden, seven eighths when somebody is looking.
    for (at, base, visible) in [(2048, 0, false), (3584, 0, true), (17_673, 1_000_000, false)] {
        assert!(!crowded(at - 1, base, visible) && crowded(at, base, visible));
    }
    assert!(!crowded(0, 0, false) && !crowded(30_000, 1_000_000, true) && crowded(31_000, 1_000_000, true));
}

fn row(rec: u32, parent: u32, name: &[u8]) -> Change {
    Change::Set(vec![Row { rec, seq: 1, parent, flags: 0, size: rec.into(), mtime: 7, name: name.to_vec() }])
}

/// A loaded index of `C:` that `n` files were added to and one was deleted from since.
fn grown(n: u32) -> Vol {
    let mut start = volume("C:", 9, 50).ix;
    (start.serial, start.journal) = (9, 42);
    let mut ix = engine::load(&engine::save(&start)).unwrap();
    let news: Vec<Change> =
        [Change::Gone(100)].into_iter().chain((0..n).map(|i| row(1000 + i, 5, format!("new {i}").as_bytes()))).collect();
    ix.apply(&news);
    ix.next_usn = 1234;
    vol("C:", ix)
}

/// Every live file of an index, however its rows are arranged.
fn files(ix: &Index) -> Vec<String> {
    let line = |i: usize| format!("{}|{}|{}|{}|{}|{}", ix.path(i), ix.rec[i], ix.seq[i], ix.size[i], ix.mtime[i], ix.flags[i]);
    let mut out: Vec<String> = (0..ix.len()).filter(|&i| !ix.is_dead(i)).map(line).collect();
    out.sort();
    out
}

#[test]
fn a_crowded_index_is_made_anew_with_every_file_and_its_place_in_the_journal() {
    let t = Temp::new();
    let dir = t.path();
    let s = shared_in(&dir, vec![grown(2100)]);
    let before = files(&s.db().vols[0].ix);
    let mut d = Watch { live: true, touched: 2101, ..drive("C:", 9) };
    let state = |s: &Shared| {
        let x = s.db();
        (x.age, x.vols[0].ix.base, x.vols[0].ix.len())
    };
    let fast = |s| Indexer { s, slow: false };
    // Somebody is looking, and there is room left: nothing happens. The other thread's drive is left alone.
    fast(&s).tidy(true, &mut d);
    slow(&s).tidy(false, &mut d);
    assert!(state(&s) == (1, 51, 2151) && d.touched == 2101 && !there(&file_of(&dir, "C:", 9)));
    fast(&s).tidy(false, &mut d);
    {
        let x = s.db();
        let ix = &x.vols[0].ix;
        assert_eq!((x.age, ix.dead, ix.base, ix.len()), (2, 0, before.len(), before.len()));
        assert_eq!((ix.next_usn, ix.journal, ix.serial, files(ix)), (1234, 42, 9, before.clone()));
    }
    assert!(d.touched == 0 && !d.untidy);
    let got = saved_index(&dir, "C:", 9).unwrap();
    assert_eq!((got.next_usn, got.journal, files(&got)), (1234, 42, before));

    // When it can't be written it is still made anew, once, and saved at the next chance.
    let s = shared_in(&format!("{dir}\\not there"), vec![grown(2100)]);
    let mut d = Watch { live: true, touched: 2101, ..drive("C:", 9) };
    fast(&s).tidy(false, &mut d);
    fast(&s).tidy(false, &mut d);
    let (age, base, len) = state(&s);
    assert!(age == 2 && base == len && d.touched == 2101 && !d.untidy);

    // One that can't be read back: the old one stays, and it is not tried every round.
    let mut odd = grown(2100);
    odd.ix.apply(&[row(9000, 5, b"a\0b")]);
    let s = shared_in(&dir, vec![odd]);
    let mut d = Watch { live: true, ..drive("C:", 9) };
    fast(&s).tidy(false, &mut d);
    assert!(d.untidy && state(&s) == (1, 51, 2152));
}

#[test]
fn what_happens_in_a_hidden_folder_changes_nothing_on_screen() {
    let mut b = Builder::new();
    assert!(b.add(5, 5, 5, F_DIR, 0, 0, b"C:"));
    assert!(b.add(10, 1, 5, F_DIR, 0, 0, b"Cache"));
    let s = shared(vec![vol("C:", b.finish())]);
    s.db().set_hidden(&strings(&["cache"]));
    s.db().watch = parse("", ".txt", 0).ok();
    let mut d = drive("C:", 1);
    let mut add = |rec, parent, name: &[u8]| Indexer { s: &s, slow: false }.update(&mut d, |ix| ix.apply(&[row(rec, parent, name)]));
    assert!(!add(20, 10, b"new.txt") && add(21, 5, b"new.txt") && !add(22, 5, b"new.md"));
    assert_eq!((d.touched, found(&s, ".txt")), (3, "new.txt".into()));
}

fn event(kind: u32, path: &str) -> Event {
    Event { kind, path: path.to_owned() }
}

#[test]
fn what_the_program_did_on_a_drive_is_handed_to_that_drive_once() {
    let mut told: Vec<Event> = [r"F:\a\b", r"G:\c", r"F:\d"].iter().map(|p| event(engine::REMOVED, p)).collect();
    let mine: Vec<String> = own_events(&mut told, "F:").into_iter().map(|e| e.path).collect();
    assert_eq!(mine, [r"a\b", "d"]);
    assert_eq!((own_events(&mut told, "F:").len(), own_events(&mut told, "G:").len(), told.len()), (0, 1, 0));
}

/// The program's own changes, on a drive nobody watches. The label is this computer's own drive, the paths are in a folder of the test.
#[test]
fn a_drive_nobody_watches_learns_what_the_program_did() {
    let t = Temp::new();
    let dir = t.path();
    fs::write(format!("{dir}\\new.txt"), "xyz").unwrap();
    let mut b = Builder::new();
    assert!(b.add(5, 5, 5, F_DIR, 0, 0, &dir.as_bytes()[..2]));
    let (mut up, mut id) = (5, 100);
    for part in dir[3..].split('\\') {
        assert!(b.add(id, 1, up, F_DIR, 0, 0, part.as_bytes()));
        (up, id) = (id, id + 1);
    }
    assert!(b.add(id, 1, up, 0, 1, 1, b"old.txt"));
    let s = shared(vec![Vol { slow: true, ..vol(&dir[..2], b.finish()) }]);
    s.mail().told = vec![event(engine::OLD_NAME, &format!("{dir}\\old.txt")), event(engine::NEW_NAME, &format!("{dir}\\new.txt"))];
    let mut d = Watch { blind: true, ..drive(&dir[..2], 1) };
    slow(&s).follow(false, &mut d);
    let x = s.db();
    let ix = &x.vols[0].ix;
    let left: Vec<_> = (0..ix.len()).filter(|&i| !ix.is_dead(i) && !ix.is_dir(i)).map(|i| (ix.path(i), ix.size[i])).collect();
    assert_eq!(left, [(format!("{dir}\\new.txt"), 3)]);
    assert!(s.mail().told.is_empty() && d.touched > 0 && !d.is_watched());
}

#[test]
fn a_folder_on_an_indexed_drive_or_in_another_folder_needs_no_index() {
    let all = [Volume { ntfs: true, live: true, ..far_drive("C:", "NTFS", 1) }];
    let asked = strings(&[r"c:\Work", r"D:\a", r"D:\a\b", r"D:\ab", r"\\s\t"]);
    assert_eq!(uncovered(&asked, &all, &[], &[]), [r"D:\a", r"D:\ab", r"\\s\t"]);
    assert_eq!(uncovered(&asked, &all, &strings(&["C:"]), &[]), [r"c:\Work", r"D:\a", r"D:\ab", r"\\s\t"]);
}

#[test]
fn file_lists_are_read_read_again_after_a_change_and_dropped() {
    let t = Temp::new();
    let path = format!("{}\\work.efu", t.path());
    let line = |path, size| engine::efu_line(path, false, size, 0, 0x20);
    fs::write(&path, format!("{}{}{}", engine::EFU_HEADER, line(r"Z:\Archive\alpha.pdf", 123), line(r"C:\alpha.txt", 1))).unwrap();
    let s = shared(vec![vol("C:", Index::default())]);
    let mut lists = vec![];
    let mut sync = |now: &[String]| {
        lists.iter_mut().for_each(|l: &mut List| l.looked = None);
        slow(&s).sync_lists(now, &mut lists);
        lists.len()
    };
    let now = std::slice::from_ref(&path);
    assert_eq!(sync(&[path.clone(), format!("{}\\none.efu", t.path())]), 2);
    assert_eq!(found(&s, "alpha"), "alpha.pdf alpha.txt");
    assert_eq!(found(&s, "filelistfilename:WORK.efu ext:pdf"), "alpha.pdf");
    assert_eq!(found(&s, "filelistfilename:other alpha"), "");
    // The drive with the same letter goes and comes without the list.
    s.db().drop_vols(&strings(&["C:"]), false);
    Indexer { s: &s, slow: false }.publish("C:", 7, Index::default());
    assert_eq!(found(&s, "alpha.txt"), "alpha.txt");
    // Damage keeps what was there, and is not read again and again.
    fs::write(&path, "no list").unwrap();
    assert_eq!((sync(now), found(&s, "alpha.pdf")), (1, "alpha.pdf".into()));
    assert!(s.mail().notes[1].contains("could not be read"));
    fs::write(&path, "Filename\nZ:\\beta.txt\n").unwrap();
    assert_eq!((sync(now), found(&s, "alpha"), found(&s, "beta")), (1, String::new(), "beta.txt".into()));
    assert_eq!((sync(&[]), found(&s, "beta"), s.db().vols.len()), (0, String::new(), 1));
}

#[test]
fn a_folder_is_indexed_watched_saved_and_forgotten() {
    let t = Temp::new();
    let dir = t.path();
    let top = format!("{dir}\\top");
    let now = std::slice::from_ref(&top);
    let file = |name: &str| format!("{top}\\{name}");
    fs::create_dir(&top).unwrap();
    fs::write(file("one.txt"), "1").unwrap();
    let s = shared_in(&dir, vec![]);
    let x = slow(&s);
    let texts = || found(&s, "ext:txt");
    let mut drives = vec![];
    x.sync_folders(now, now, &[], &mut drives);
    assert!(drives.len() == 1 && drives[0].need && texts().is_empty());
    assert_eq!(
        (x.make(&mut drives[0]), texts(), found(&s, &format!("\"{}\"", file("one")))),
        (Made::Done, "one.txt".into(), "one.txt".into())
    );
    fs::write(file("two.txt"), "2").unwrap();
    for _ in 0..100 {
        x.follow(false, &mut drives[0]);
        if texts() == "one.txt two.txt" {
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(texts(), "one.txt two.txt");
    // A scan that was stopped, and a folder that is gone, change nothing.
    s.halt[1].store(true, Relaxed);
    x.make(&mut drives[0]);
    assert!(drives[0].need && texts() == "one.txt two.txt");
    s.halt[1].store(false, Relaxed);
    // Ending saves it, and the next start has it at once.
    x.sync_folders(&[], now, now, &mut drives);
    assert!(drives.is_empty() && texts().is_empty());
    fs::remove_dir_all(&top).unwrap();
    x.sync_folders(now, now, &[], &mut drives);
    assert_eq!(texts(), "one.txt two.txt");
    assert_eq!((x.make(&mut drives[0]), drives[0].missed, drives[0].need, texts()), (Made::Away, true, false, "one.txt two.txt".into()));
    // Once it is back it is found again, but not before its time.
    let at = |secs| Instant::now() + Duration::from_secs(secs);
    let mut look_at = |secs| {
        drives[0].look_for(at(secs));
        (drives[0].lost, drives[0].need, drives[0].tries)
    };
    look_at(0);
    assert_eq!(look_at(60), (true, false, 1));
    fs::create_dir(&top).unwrap();
    fs::write(file("three.txt"), "3").unwrap();
    assert_eq!(look_at(100), (true, false, 1));
    assert_eq!(look_at(200), (true, true, 2));
    assert_eq!((x.make(&mut drives[0]), drives[0].lost, drives[0].missed, texts()), (Made::Done, false, false, "three.txt".into()));
    drives[0].look_for(at(9000));
    assert!(!drives[0].need);
    // Taking it out of the settings takes the file with its names too.
    let saved = file_of(&dir, &top, folder_serial(&top));
    assert!(there(&saved));
    x.sync_folders(&[], &[], now, &mut drives);
    assert!(!there(&saved));
}

#[test]
fn looking_for_what_went_away_gets_rarer_and_a_long_watch_counts_anew() {
    assert_eq!([0, 1, 6, 1000].map(|n| pause(n).as_secs()), [30, 60, 1920, 1920]);
    let start = Instant::now();
    let after = |secs| start + Duration::from_secs(secs);
    let mut d = Watch { folder: true, tries: 5, since: Some(start), ..drive(r"\\srv\s", 1) };
    d.lose(after(1));
    assert_eq!((d.lost, d.tries, d.next), (true, 5, Some(after(961))));
    d.lost = false;
    d.lose(after(7200));
    assert_eq!((d.lost, d.tries, d.next), (true, 0, Some(after(7230))));
    let mut own = drive("C:", 1);
    own.lose(start);
    assert!(!own.lost);
}

#[test]
fn a_drive_that_answers_nothing_is_left_alone_for_longer_each_time() {
    let s = shared(vec![]);
    let mut d = Watch { live: true, ..drive("1:", 1) };
    for wait in [2, 4, 8] {
        d.need = false;
        let from = Instant::now();
        Indexer { s: &s, slow: false }.make(&mut d);
        let rest = d.rest.unwrap() - from;
        // Without an index it stays on the list.
        assert!(d.need && rest >= Duration::from_secs(wait) && rest < Duration::from_secs(wait + 1));
    }
    let start = Instant::now();
    (0..100).for_each(|_| d.put_off(start));
    assert_eq!(d.rest, Some(start + Duration::from_secs(64)));
    assert!(unasked(false, true, None) && !unasked(crate::settings::foreign(NETWORK), false, Some(0)));
}
