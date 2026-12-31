//! What can be done with results: open, show, copy, delete, rename and drag.

use crate::names::*;
use crate::settings::note_recent;
use crate::shared::M_FOUND;
use crate::text::grouped;
use crate::ui::*;
use crate::win::*;
use seekling_engine::{Event, Fact, NEW_NAME, OLD_NAME, REMOVED};
use seekling_native as native;
use std::sync::atomic::AtomicBool;

/// Puts the focus back where it was before something else had it. Windows gives it to the window, and that to the search box, but whoever
/// deletes or renames in the list goes on there.
pub fn keep_focus<T>(f: impl FnOnce() -> T) -> T {
    let was = focused();
    let out = f();
    if !was.is_none() && focused() != was {
        focus(was);
    }
    out
}

/// The paths of the selected results, and none if nothing is selected: what changes files must not guess which.
pub fn picked(l: &Look, most: usize) -> Vec<String> {
    paths_at(l, &list_selected(l.list, most)).into_iter().map(|p| p.0).collect()
}

/// The same, but with nothing selected and `first`, the first result. That is what Enter means in the search box. In the list and its menu
/// it would be a file nobody chose, because a refresh can take the selected one away.
fn picked_or_first(l: &Look, most: usize, first: bool) -> Vec<String> {
    let mut at = list_selected(l.list, most);
    if first && at.is_empty() {
        at.push(0);
    }
    paths_at(l, &at).into_iter().map(|p| p.0).collect()
}

fn shares() -> Vec<String> {
    data(|d| d.settings.shares()).unwrap_or_default()
}

/// `openable` with the folders on servers that are in the settings.
pub fn may_open(path: &str) -> Option<String> {
    openable(path, &if path.starts_with(r"\\") { shares() } else { vec![] })
}

/// The files that can be copied, deleted or dragged. A drive is none.
fn movable(all: &[String]) -> Vec<String> {
    all.iter().filter(|p| p.len() > 3 && may_open(p).is_some()).cloned().collect()
}

/// Says why nothing happened to `n` results whose paths Windows would take for something else.
pub fn refused(n: usize) {
    if n == 0 {
        return;
    }
    let what = if n == 1 { "This file or folder was".to_owned() } else { format!("{} files or folders were", grouped(n)) };
    tell(
        &format!(
            "{what} left out.\n\nA name in the path ends in a dot or a space, or has a character that Windows doesn't allow. Windows could take a different file instead. Files on a server can be used only from folders that you added."
        ),
        MB_ICONWARNING,
    );
}

/// Remembers the search on screen, because something was done with its results.
pub fn used(l: &Look) {
    let text = text_of(l.edit);
    data(|d| note_recent(&mut d.recent, &text));
}

/// Whether so many are selected that a command would leave some out. Says so.
pub fn too_many(l: &Look, most: usize, what: &str) -> bool {
    let over = list_selected_count(l.list) > most;
    if over {
        tell(&format!("Up to {} files can be {what} at once.", grouped(most)), MB_ICONWARNING);
    }
    over
}

pub fn open_selected(l: &Look, first: bool) {
    used(l);
    if too_many(l, MANY, "opened") {
        return;
    }
    let all = picked_or_first(l, MANY, first);
    if all.len() > 10 && !agrees(&format!("Open {} files?", all.len()), MB_ICONWARNING) {
        return;
    }
    let (mut bad, mut opened) = (0, Vec::new());
    for p in all {
        let Some(full) = may_open(&p) else {
            bad += 1;
            continue;
        };
        if execute(l.main, None, &full, Some(split_path(&full).0), false) {
            opened.push(p);
        }
    }
    count_runs(l, &opened);
    refused(bad);
}

/// Counts files that were opened. The order of the list stays until the next search, so that nothing jumps away.
fn count_runs(l: &Look, opened: &[String]) {
    if !opened.is_empty() && settings().count_runs {
        let mut x = l.s.db();
        opened.iter().for_each(|p| x.runs.add(p));
        drop(x);
        l.s.wires.dates.set();
        show_runs(l);
    }
}

/// Draws the counts again.
pub fn show_runs(l: &Look) {
    if l.has_column(7) {
        data(Data::forget_row);
        invalidate(l.list, None, false);
    }
}

/// Opens each file's folder with the file selected.
pub fn reveal_selected(l: &Look, first: bool) {
    used(l);
    if too_many(l, 10, "shown in their folders") {
        return;
    }
    let all = picked_or_first(l, 10, first);
    let good: Vec<String> = all.iter().filter_map(|p| may_open(p)).collect();
    good.iter().for_each(|p| reveal(p));
    refused(all.len() - good.len());
}

pub fn properties(l: &Look, first: bool) {
    if let Some(p) = picked_or_first(l, 1, first).first() {
        match may_open(p) {
            Some(full) => _ = execute(l.main, Some("properties"), &full, Some(split_path(&full).0), true),
            None => refused(1),
        }
    }
}

/// Asks before copying so many that it takes a while.
fn copies(l: &Look, what: &str) -> bool {
    let n = list_selected_count(l.list);
    n <= 100_000 || agrees(&format!("Copy {} {what}? This can take a while.", grouped(n)), MB_ICONWARNING)
}

/// Copies the selected paths, or only their names, one to a line.
pub fn copy_text(l: &Look, names: bool) {
    if !copies(l, if names { "names" } else { "paths" }) {
        return;
    }
    let all = picked(l, usize::MAX);
    let lines: Vec<&str> = all.iter().map(|p| if names { split_path(p).1 } else { p }).collect();
    if !lines.is_empty() {
        set_clipboard(l.main, &[(TEXT, text_bytes(&lines.join("\r\n")))]);
    }
}

/// Copies or cuts the selected files, as Explorer does, so that they can be pasted there. Their paths go along as text.
pub fn copy_files(l: &Look, cut: bool) {
    if !copies(l, "files") {
        return;
    }
    let all = picked(l, usize::MAX);
    let files = movable(&all);
    used(l);
    if !files.is_empty() {
        // To move them, or to copy or link them.
        let how: u32 = if cut { 2 } else { 5 };
        let paths = text_bytes(&files.join("\r\n"));
        let effect = clipboard_format("Preferred DropEffect");
        set_clipboard(l.main, &[(FILES, drop_files(&files)), (effect, how.to_le_bytes().to_vec()), (TEXT, paths)]);
    }
    refused(all.len() - files.len());
}

/// The most files that one deletion or drag, or Explorer's menu, takes.
pub const MANY: usize = 1000;

/// Deletes the selected files through Explorer's own code: into the recycle bin, or for good if `forever`. For good always asks, and so does
/// a drive without a recycle bin.
pub fn delete_selected(l: &Look, forever: bool) {
    if too_many(l, MANY, "deleted") {
        return;
    }
    let all = picked(l, MANY);
    let good = movable(&all);
    refused(all.len() - good.len());
    let files = outermost(&good);
    let ask = || agrees(&format!("Move {} files to the recycle bin?", grouped(files.len())), MB_ICONWARNING);
    if files.is_empty() || (!forever && files.len() > 10 && !ask()) {
        return;
    }
    let done = keep_focus(|| delete_files(l.main, &files, forever));
    // Only what is gone: the user may have said no.
    let gone = |p: &String| {
        let (folder, name) = split_path(p);
        matches!(native::facts(folder, &[name.to_owned()], &AtomicBool::new(false)).as_slice(), [Fact::Gone])
    };
    report(l, files.iter().filter(|p| gone(p)).map(|p| Event { kind: REMOVED, path: p.clone() }).collect());
    if done.missing > 0 {
        tell(&format!("{} of them could not be found.", grouped(done.missing)), MB_ICONWARNING);
    } else if !done.tried {
        tell("Windows could not delete this.", MB_ICONWARNING);
    }
}

/// Whether a path is on one of the `slow` drives, or in one of the folders among them, without being `followed`.
pub fn unseen(path: &str, slow: &[String], followed: &[String]) -> bool {
    let within = |label: &&String| path.strip_prefix(label.as_str()).is_some_and(|rest| rest.starts_with('\\'));
    slow.iter().filter(within).any(|label| !followed.contains(label))
}

/// Tells the index threads what the program did, for drives and folders whose changes nobody reports.
fn report(l: &Look, events: Vec<Event>) {
    let slow: Vec<String> = l.s.db().vols.iter().filter(|v| v.slow).map(|v| v.label.clone()).collect();
    let mut m = l.s.mail();
    for e in events {
        if m.told.len() < 10_000 && unseen(&e.path, &slow, &m.followed) {
            m.told.push(e);
        }
    }
    drop(m);
    // The journals have it already.
    l.s.wake();
}

/// Lets the user edit the name of the focused file, in the list.
pub fn start_rename(l: &Look) {
    // The focused one if it is selected, else the first that is.
    let Some(i) = list_next(l.list, None, FOCUSED | SELECTED).or_else(|| list_next(l.list, None, SELECTED)) else { return };
    let Some((path, dir)) = paths_at(l, &[i]).pop() else { return };
    if may_open(&path).is_none() {
        refused(1);
        return;
    }
    if renamed_path(&path, "x").is_none() {
        return;
    }
    let units = stem_units(split_path(&path).1, dir);
    data(|d| d.editing = Some(path));
    if let Some(name) = list_edit(l.list, i) {
        limit_text(name, 255);
        select_text(name, 0, units as isize);
    } else {
        data(|d| d.editing = None);
    }
}

/// Renames the file whose name was edited, if one was.
pub fn finish_rename(l: &Look) {
    let Some((path, name)) = data(|d| d.renamed.take()).flatten() else { return };
    // Results that came while the name was being edited.
    post(l.main, M_FOUND, 0, 0);
    if name.is_empty() || name == split_path(&path).1 {
        return;
    }
    match rename(&path, &name, &shares()) {
        Err(why) => tell(&why, MB_ICONWARNING),
        Ok(to) => {
            l.s.db().runs.moved(&path, &to);
            l.s.wires.dates.set();
            report(l, vec![Event { kind: OLD_NAME, path }, Event { kind: NEW_NAME, path: to }]);
        }
    }
}

/// Renames a file and never replaces another one. Its new path, or what went wrong.
pub fn rename(path: &str, name: &str, shares: &[String]) -> Result<String, String> {
    if let Some(why) = bad_name(name) {
        return Err(why.to_owned());
    }
    let from = openable(path, shares).ok_or("This file can't be renamed here.")?;
    let to = renamed_path(&from, name).ok_or("A drive can't be renamed here.")?;
    let why = |e: std::io::Error| match e.raw_os_error().unwrap_or_default() {
        2 | 3 => "It is not there any more.".to_owned(),
        5 => "Windows doesn't allow it. You may not have the right to change it, or it is in use.".to_owned(),
        32 | 33 => "Another program is using it.".to_owned(),
        80 | 183 => format!("There is already something called {name} in this folder."),
        e => format!("Windows could not rename it (error {e})."),
    };
    move_file(&from, &to).map_err(why)?;
    Ok(to)
}

/// Lets the user drag the selected files to another program.
pub fn drag_selected(l: &Look) {
    // The button may be up again by now.
    if !held(VK_LBUTTON) {
        return;
    }
    let all = picked(l, MANY + 1);
    let files = movable(&all);
    // All or none: a file left behind without a word would be missed too late.
    if !files.is_empty() && files.len() == all.len() && all.len() <= MANY {
        drag_files(l.main, &files);
    }
}
