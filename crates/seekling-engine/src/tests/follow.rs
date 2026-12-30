use super::*;
use std::collections::HashMap;

#[test]
fn sorting_by_digits_agrees_with_sorting_by_comparing() {
    many(|_, t| {
        let ks: Vec<Ranked> = (0..3000)
            .map(|i| {
                let r = t.next();
                // Many equal keys, small ones, and ones that use every bit.
                let key = match r % 4 {
                    0 => 7,
                    1 => (r >> 8) % 90,
                    2 => r >> 30,
                    _ => r,
                };
                Ranked { key, row: 3000 - i }
            })
            .collect();
        let mut want: Vec<(u64, usize, u32)> = ks.iter().enumerate().map(|(i, k)| (k.key, i, k.row)).collect();
        want.sort_unstable();
        assert_eq!(sorted(ks), want.iter().map(|w| w.2).collect::<Vec<_>>());
    });
    assert_eq!(sorted((0..2000).map(|_| Ranked { key: 5, row: 3 }).collect()).len(), 2000);
    assert!(sorted(vec![]).is_empty());
}

/// The names that are left out, sorted.
fn left_out(ix: &Index, bits: &[u64]) -> String {
    let mut out: Vec<String> = (0..ix.len()).filter(|&i| !ix.is_dead(i) && is_hidden(bits, i)).map(|i| ix.path(i)).collect();
    out.sort();
    out.join(",")
}

#[test]
fn folders_to_leave_out_by_path_and_by_name() {
    let ix = sample();
    let hidden = |folders: &[&str]| ix.hidden(&Hide::new(folders));
    let out = |folder: &str| left_out(&ix, &hidden(&[folder]));
    assert!(hidden(&[]).is_empty() && Hide::new(&["", r"\"]).is_empty());
    let src = r"C:\Projects\src,C:\Projects\src\Straße Übung.txt,C:\Projects\src\a report (1).tmp,C:\Projects\src\main.blood";
    for same in [r"c:\PROJECTS\Src\", r"C:\Projects\src", "SRC"] {
        assert_eq!(out(same), src);
    }
    // Not the same path, part of a name, and a file.
    for no in [r"C:\src", r"D:\Projects\src", r"Projects\src", "sr", r"C:\Projects\sr", "backup.zip", r"C:\backup.zip"] {
        assert_eq!(out(no), "", "{no}");
    }
    let mut all = vec![u64::MAX];
    leave_hidden(&mut all, &hidden(&["projects"]));
    assert_eq!(all[0].count_ones(), 64 - 7);
    // No bits hide nothing, whatever is asked.
    leave_hidden(&mut all, &[]);
    assert!(all[0].count_ones() == 57 && !is_hidden(&[], 3));
}

#[test]
fn folders_that_are_left_out_follow_changes() {
    const DIRS: [&str; 6] = ["d1", "d2", "secret", "ünter", "plain", "other"];
    many(|_, t| {
        let hide = Hide::new(&[r"C:\d1", "secret", r"C:\d2\Ünter"]);
        let mut ix = build(&[row(5, 5, "C:", true, 0)]);
        let mut bits = ix.hidden(&hide);
        for _ in 0..120 {
            let mut batch = Vec::new();
            for _ in 0..3 {
                let rec = 100 + t.pick(24) as u32;
                let up = if t.flip(3) { 5 } else { 100 + t.pick(12) as u32 };
                let dir = rec < 112;
                let name = if dir { DIRS[t.pick(6)].into() } else { format!("f{rec}") };
                batch.push(if t.flip(11) { Change::Gone(rec) } else { set(row(rec, up, &name, dir, 1)) });
            }
            let hits = ix.apply(&batch);
            ix.hidden_again(&hide, &mut bits, &hits);
            assert_eq!(left_out(&ix, &bits), left_out(&ix, &ix.hidden(&hide)));
        }
    });
}

/// The folder part of a path and the last name in it.
fn split(path: &str) -> (&str, &str) {
    path.rsplit_once('\\').unwrap_or(("", path))
}

fn join(up: &str, name: &str) -> String {
    if up.is_empty() { name.into() } else { format!(r"{up}\{name}") }
}

/// A made-up disk: paths and whether each is a folder.
#[derive(Default)]
pub(super) struct Disk {
    pub at: HashMap<String, bool>,
    pub events: Vec<Event>,
}

impl Disk {
    fn say(&mut self, kind: u32, path: &str) {
        self.events.push(Event { kind, path: path.into() });
    }

    pub fn add(&mut self, path: &str, dir: bool) {
        if !self.at.contains_key(path) {
            self.at.insert(path.into(), dir);
            self.say(ADDED, path);
        }
    }

    /// Everything at and below a path, the deepest first.
    fn tree(&self, path: &str) -> Vec<String> {
        let below = format!(r"{path}\");
        let mut out: Vec<String> = self.at.keys().filter(|p| *p == path || p.starts_with(&below)).cloned().collect();
        out.sort_by_key(|p| std::cmp::Reverse(p.len()));
        out
    }

    pub fn delete(&mut self, path: &str) {
        for p in self.tree(path) {
            self.at.remove(&p);
            self.say(REMOVED, &p);
        }
    }

    /// As Windows tells it: a new name in the same folder is a rename, and another folder is a removal and an addition.
    /// Without `to` it goes to the recycle bin, where it has another name.
    pub fn shift(&mut self, from: &str, to: &str) {
        if self.at.contains_key(to) || to == from || to.starts_with(&format!(r"{from}\")) {
            return;
        }
        for p in self.tree(from) {
            let dir = self.at.remove(&p).unwrap();
            if !to.is_empty() {
                self.at.insert(format!("{to}{}", &p[from.len()..]), dir);
            }
        }
        if !to.is_empty() && split(from).0 == split(to).0 {
            self.say(OLD_NAME, from);
            self.say(NEW_NAME, to);
        } else {
            self.say(REMOVED, from);
            self.say(ADDED, if to.is_empty() { "bin" } else { to });
        }
    }

    /// What a scan of a folder of the made-up disk gives.
    fn scan(&self, top: &str) -> Builder {
        let mut b = Builder::new();
        let _ = b.add(ROOT_REC, 0, ROOT_REC, F_DIR, 0, 0, b"X:");
        let mut recs = HashMap::from([(top.to_owned(), ROOT_REC)]);
        for (p, rec) in self.tree(top).into_iter().rev().filter(|p| p != top).zip(17..) {
            let (up, name) = split(&p);
            let _ = b.add(rec, 0, recs[up], if self.at[&p] { F_DIR } else { 0 }, 0, 0, name.as_bytes());
            recs.insert(p, rec);
        }
        b
    }

    /// Every path, sorted.
    pub fn paths(&self) -> Vec<String> {
        let mut all: Vec<String> = self.at.keys().cloned().collect();
        all.sort();
        all
    }

    /// Something happens on the disk.
    pub fn step(&mut self, t: &mut Tape) {
        // Few names, so that they come back, also in other capitals and in other folders.
        let all = self.paths();
        let mut dirs = vec![String::new()];
        dirs.extend(all.iter().filter(|p| self.at[*p]).cloned());
        let up = &dirs[t.pick(dirs.len())];
        let path = join(up, ["a", "A", "b", "src", "é", "index.js"][t.pick(6)]);
        if path.len() > 60 {
            return;
        }
        let any = if all.is_empty() { "" } else { &all[t.pick(all.len())] };
        match t.pick(9) {
            0..=2 => self.add(&path, true),
            3 | 4 => self.add(&path, false),
            _ if all.is_empty() => {}
            5 => self.delete(any),
            6 => self.shift(any, &path),
            // The same name in another folder.
            7 => self.shift(any, &join(up, split(any).1)),
            _ => {
                if all.len() > 6 && t.flip(16) {
                    self.shift(any, "");
                }
            }
        }
    }
}

/// Does what the program does with a batch of events.
fn follow(ix: &mut Index, d: &mut Disk) {
    let t = trace(&std::mem::take(&mut d.events));
    ix.move_folders(&t.moves);
    let fact = |p: &String| match d.at.get(p) {
        Some(&dir) => Fact::Here { flags: if dir { F_DIR } else { 0 }, size: 0, mtime: 0, link: false },
        None => Fact::Gone,
    };
    let facts: Vec<Fact> = t.touched.iter().map(fact).collect();
    let (_, fresh) = ix.settle_paths(&t.touched, &facts);
    for p in fresh {
        ix.graft(&p, &d.scan(&p));
    }
}

/// The index has the paths of the disk and no others.
fn agrees(ix: &Index, d: &Disk) {
    let live = (0..ix.len()).filter(|&i| !ix.is_dead(i) && ix.parent[i] != NONE);
    let mut got: Vec<(String, bool)> = live.map(|i| (ix.path(i)[3..].to_owned(), ix.is_dir(i))).collect();
    got.sort();
    let want: Vec<(String, bool)> = d.paths().into_iter().map(|p| (p.clone(), d.at[&p])).collect();
    assert_eq!(got, want);
}

fn empty_disk() -> (Index, Disk) {
    (build(&[row(5, 5, "X:", true, 0)]), Disk::default())
}

#[test]
fn what_windows_reports_about_paths_keeps_an_index_right() {
    many(|_, t| {
        let (mut ix, mut d) = empty_disk();
        for _ in 0..400 {
            d.step(t);
            // Batches of all lengths, some with enough paths for the table of children.
            if t.flip(6) {
                follow(&mut ix, &mut d);
                agrees(&ix, &d);
            }
        }
        follow(&mut ix, &mut d);
        agrees(&ix, &d);
    });
}

#[test]
fn a_folder_that_left_is_not_taken_for_the_new_one_in_its_place() {
    let (mut ix, mut d) = empty_disk();
    d.add("top", true);
    d.add(r"top\old.txt", false);
    follow(&mut ix, &mut d);
    // To the recycle bin, and a new one of the same name before anybody looks.
    d.shift("top", "");
    d.add("top", true);
    d.add(r"top\new.txt", false);
    follow(&mut ix, &mut d);
    agrees(&ix, &d);
    assert_eq!(ix.live(), 3);
}

/// Not in the Blood version, which leaves the file in the index when the batch is long.
#[test]
fn a_folder_takes_the_place_of_a_file_in_a_batch_of_any_length() {
    for others in [0, 100] {
        let (mut ix, mut d) = empty_disk();
        d.add("a", true);
        d.add("src", false);
        follow(&mut ix, &mut d);
        d.delete("src");
        d.shift("a", "src");
        for i in 0..others {
            d.add(&format!("f{i}"), false);
            d.delete(&format!("f{i}"));
        }
        follow(&mut ix, &mut d);
        agrees(&ix, &d);
    }
}

#[test]
fn a_removal_and_an_addition_are_a_move_only_if_the_name_stays() {
    for (to, want) in [(r"x\a", r"x\a"), ("b", "")] {
        let t = trace(&[Event { kind: REMOVED, path: "a".into() }, Event { kind: ADDED, path: to.into() }]);
        assert_eq!(t.moves, [("a".to_owned(), want.to_owned())]);
    }
}

fn all_rooted(ix: &Index) -> bool {
    (0..ix.len()).all(|i| ix.is_dead(i) || ix.rooted(i))
}

#[test]
fn events_that_make_no_sense_are_survived() {
    let (mut ix, mut d) = empty_disk();
    d.add("a", true);
    d.add(r"a\b", true);
    for (kind, path) in [
        (NEW_NAME, "a"),
        (OLD_NAME, "a"),
        (REMOVED, r"x\y\z"),
        (ADDED, r"\"),
        (ADDED, r"a\\b"),
        (3, ""),
        (77, r"a\b"),
        (OLD_NAME, r"a\b"),
        (NEW_NAME, r"a\b\c"),
    ] {
        d.say(kind, path);
    }
    let t = trace(&d.events);
    ix.move_folders(&t.moves);
    ix.settle_paths(&t.touched, &vec![Fact::Here { flags: F_DIR, size: 1, mtime: 1, link: true }; t.touched.len()]);
    assert!(all_rooted(&ix));
    // Fewer facts than paths, and a folder that isn't there.
    ix.settle_paths(&["q".into(), "w".into()], &[Fact::Unknown]);
    assert!(ix.graft("nowhere", &d.scan("a")).is_empty());
}

const NAMELESS: [&str; 6] = [r"\", r"b\", ".", "..", r"b\..", "b\\x\0y"];

#[test]
fn a_reported_path_without_a_usable_name_is_not_put_in_the_index() {
    for path in NAMELESS {
        let (mut ix, mut d) = empty_disk();
        d.add("b", true);
        follow(&mut ix, &mut d);
        let here = Fact::Here { flags: F_DIR, size: 0, mtime: 0, link: false };
        let (_, fresh) = ix.settle_paths(&[path.into(), r"b\good".into()], &[here; 2]);
        assert_eq!((&fresh[..], ix.live()), (&[r"b\good".to_owned()][..], 3), "{path}");
        // A saved index with such a name is refused.
        assert_eq!(load(&save(&ix)).map(|ix| ix.len()), Ok(3), "{path}");
    }
}

#[test]
fn a_folder_that_is_reported_to_have_moved_to_an_unusable_name_is_gone() {
    for path in NAMELESS {
        let (mut ix, mut d) = empty_disk();
        d.add("a", true);
        d.add(r"a\in", false);
        d.add("b", true);
        follow(&mut ix, &mut d);
        let t = trace(&[Event { kind: OLD_NAME, path: "a".into() }, Event { kind: NEW_NAME, path: path.into() }]);
        assert_eq!(t.moves, [("a".to_owned(), path.to_owned())]);
        ix.move_folders(&t.moves);
        assert_eq!((ix.live(), load(&save(&ix)).map(|ix| ix.len())), (2, Ok(2)), "{path}");
    }
}

fn entry(next: u32, kind: u32, name: &str) -> Vec<u8> {
    let name: Vec<u8> = name.encode_utf16().flat_map(u16::to_le_bytes).collect();
    [&next.to_le_bytes()[..], &kind.to_le_bytes(), &(name.len() as u32).to_le_bytes(), &name].concat()
}

/// Two reports about a folder.
pub(super) fn report_sample() -> Vec<u8> {
    [entry(20, 1, r"a\é"), vec![0, 0], entry(0, 5, "b")].concat()
}

#[test]
fn reports_are_read_and_what_is_wrong_with_them_ends_them() {
    let mut d = report_sample();
    let event = |kind, path: &str| Event { kind, path: path.into() };
    assert_eq!(reported(&d), [event(ADDED, r"a\é"), event(NEW_NAME, "b")]);
    // Cut short in the second one, and lengths and steps beyond the end.
    assert_eq!([33, 11, 0].map(|n| reported(&d[..n]).len()), [1, 0, 0]);
    // A length that can't be ends it, even if the step to the next one looks right.
    let mut bad = d.clone();
    bad[8..12].copy_from_slice(&200u32.to_le_bytes());
    assert!(reported(&bad).is_empty());
    d[..4].copy_from_slice(&u32::MAX.to_le_bytes());
    assert_eq!(reported(&d).len(), 1);
    d[8..12].copy_from_slice(&0xFFFF_FFFEu32.to_le_bytes());
    assert!(reported(&d).is_empty());
}

#[test]
fn no_byte_string_can_crash_the_reader_of_reports() {
    many(|_, t| {
        let d: Vec<u8> = (0..t.pick(200)).map(|_| if t.flip(3) { t.byte() } else { t.pick(20) as u8 }).collect();
        let t = trace(&reported(&d));
        let mut ix = sample();
        ix.move_folders(&t.moves);
        ix.settle_paths(&t.touched, &[]);
        assert!(all_rooted(&ix));
    });
}

#[test]
fn case_and_words_for_kinds_of_file() {
    let ix = table(&[
        (5, 5, F_DIR, 0, 0, "X:"),
        (100, 5, 0, 1, 1, "README.md"),
        (101, 5, 0, 1, 1, "readme.txt"),
        (102, 5, 0, 1, 1, "ReadMe"),
        (103, 5, 0, 1, 1, "Éa.mp3"),
        (104, 5, 0, 1, 1, "éa.MP3"),
        (105, 5, 0, 1, 1, "a.mp4"),
        // A folder is no document, whatever it is called.
        (200, 5, F_DIR, 0, 0, "README.doc"),
    ]);
    for (text, want) in [
        ("case:README", 2),
        ("case:readme", 1),
        ("CASE:ReadMe", 1),
        ("case:ME", 2),
        ("case:Me", 1),
        ("case:\"Éa\"", 1),
        ("case:éa", 1),
        ("!case:README", 6),
        ("audio:", 2),
        ("Audio:éa", 2),
        ("audio:x", 0),
        ("doc:readme", 2),
        ("video: | audio:", 3),
        ("image:", 0),
    ] {
        assert_eq!(hits(&ix, text), want, "{text}");
    }
    assert!(parse("case:", ZERO).is_err() && parse("case: a", ZERO).is_err());
}
