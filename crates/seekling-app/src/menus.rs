//! The menus, and what the settings menu does.

use crate::files::*;
use crate::names::split_path;
use crate::save::save_list;
use crate::settings::*;
use crate::shared::{M_NEWS, Yes};
use crate::start::KEYS;
use crate::tasks::save_settings;
use crate::text::*;
use crate::ui::*;
use crate::win::*;
use seekling_engine::{RELEASE_PAGE, definition, set_own};
use seekling_native::Volume;

/// A menu, and what each of its entries stands for.
struct Choices<T>(Vec<T>);

impl<T> Choices<T> {
    fn add(&mut self, m: &Menu, what: T, text: &str, checked: bool) {
        self.0.push(what);
        m.item(self.0.len(), text, checked);
    }
    fn ask(mut self, m: Menu, at: (i32, i32), right: bool) -> Option<T> {
        let main = look()?.main;
        let i = m.choose(main, at, right).checked_sub(1)?;
        (i < self.0.len()).then(|| self.0.swap_remove(i))
    }
}

/// Applies a changed setting to the running app.
fn change(f: impl FnOnce(&mut Settings)) {
    data(|d| f(&mut d.settings));
}

/// Hides folders from the results, or shows them again.
fn hide(l: &Look, f: impl FnOnce(&mut Vec<String>)) {
    change(|s| f(&mut s.hide));
    l.s.db().set_hidden(&settings().hide);
    l.s.wires.find.set();
}

/// What the saved searches offer.
enum Search {
    /// Saves this one, or forgets it.
    Toggle,
    /// Saves or removes a filter of the user's own.
    Define(String, String),
    /// Puts this into the search box.
    Use(String),
}

/// Saved and recent searches.
pub fn saved_menu(l: &Look) {
    let text = text_of(l.edit);
    let text = text.trim_ascii();
    let recent = data(|d| d.recent.clone()).unwrap_or_default();
    let Settings { saved, own, .. } = settings();
    let made = definition(text);
    let defines = made.is_some();
    let (m, mut c) = (Menu::new(), Choices(vec![]));
    if let Some((name, query)) = made {
        let what = if query.is_empty() { "Remove" } else { "Save" };
        let label = format!("{what} the filter {name}:");
        c.add(&m, Search::Define(name, query), &label, false);
    } else if !text.is_empty() {
        let known = saved.iter().any(|x| x == text);
        c.add(&m, Search::Toggle, if known { "Forget this search" } else { "Save this search" }, false);
    } else if saved.is_empty() && recent.is_empty() && own.is_empty() {
        m.grey("No searches yet");
    }
    if !own.is_empty() {
        m.line();
    }
    for (name, query) in &own {
        let full = if defines { format!("{name}: ") } else { format!("{name}: {text}").trim_ascii_end().to_owned() };
        c.add(&m, Search::Use(full), &short(&format!("{name}:   {query}")), false);
    }
    for (list, ticked) in [(saved, true), (recent, false)] {
        if !list.is_empty() {
            m.line();
        }
        for q in list {
            let (label, ticked) = (short(&q), ticked && q == text);
            c.add(&m, Search::Use(q), &label, ticked);
        }
    }
    let pick = match c.ask(m, on_screen(l.main, l.px(40), l.px(46)), false) {
        None => return,
        Some(Search::Toggle) => return change(|s| toggle_saved(&mut s.saved, text)),
        Some(Search::Define(name, query)) => {
            change(|s| set_own(&mut s.own, &name, &query));
            if query.is_empty() { String::new() } else { format!("{name}: ") }
        }
        Some(Search::Use(q)) => q,
    };
    set_text(l.edit, &pick);
    focus(l.edit);
    cursor_to_end(l.edit);
}

/// The folder the menu offers to hide: the first selected one, or the one the first selected file is in. Never a drive.
fn to_hide(l: &Look) -> Option<String> {
    let (path, dir) = paths_at(l, &list_selected(l.list, 1)).pop()?;
    let folder = if dir { path } else { split_path(&path).0.to_owned() };
    (folder.len() > 3 && may_open(&folder).is_some()).then_some(folder)
}

/// The menu for the selected results. `at` has the point on the screen, or -1 if it was asked for by key.
pub fn result_menu(l: &Look, at: isize) {
    if list_selected_count(l.list) == 0 {
        return;
    }
    let point = if at == -1 {
        // Under the window's search box.
        on_screen(l.main, l.px(40), l.px(130))
    } else {
        // Two signed halves: a screen can be left of the first or above it.
        (i32::from(at as i16), i32::from((at >> 16) as i16))
    };
    type Do = Box<dyn Fn(&Look)>;
    let (m, mut c) = (Menu::new(), Choices::<Do>(vec![]));
    c.add(&m, Box::new(|l| open_selected(l, false)), "Open\tEnter", false);
    c.add(&m, Box::new(|l| reveal_selected(l, false)), "Open containing folder\tCtrl+Enter", false);
    m.line();
    c.add(&m, Box::new(|l| copy_files(l, false)), "Copy\tCtrl+C", false);
    c.add(&m, Box::new(|l| copy_files(l, true)), "Cut\tCtrl+X", false);
    c.add(&m, Box::new(|l| copy_text(l, false)), "Copy path\tCtrl+Shift+C", false);
    c.add(&m, Box::new(|l| copy_text(l, true)), "Copy name", false);
    c.add(&m, Box::new(save_list), "Save the whole list…\tCtrl+S", false);
    m.line();
    c.add(&m, Box::new(start_rename), "Rename\tF2", false);
    c.add(&m, Box::new(|l| delete_selected(l, false)), "Delete\tDel", false);
    if let Some(folder) = to_hide(l) {
        let name = split_path(&folder).1.to_owned();
        let sub = Menu::new();
        let (this, every) = (menu_text(&folder), format!("Every folder named {}", menu_text(&name)));
        c.add(&sub, Box::new(move |l| hide(l, |list| add_hidden(list, &folder))), &this, false);
        c.add(&sub, Box::new(move |l| hide(l, |list| add_hidden(list, &name))), &every, false);
        m.sub(sub, "Hide from results");
    }
    m.line();
    c.add(&m, Box::new(|l| properties(l, false)), "Properties\tAlt+Enter", false);
    c.add(&m, Box::new(move |l| explorer_menu(l, point)), "More options…", false);
    m.set_default(1);
    if let Some(f) = c.ask(m, point, false) {
        f(l);
    }
}

/// Explorer's own menu for the selected files.
fn explorer_menu(l: &Look, at: (i32, i32)) {
    if too_many(l, MANY, "handed to Explorer") {
        return;
    }
    let all = picked(l, MANY);
    let files: Vec<String> = all.iter().filter_map(|p| may_open(p)).collect();
    // Not for some of them only: the menu can delete.
    if files.len() != all.len() {
        refused(all.len() - files.len());
        return;
    }
    let Some(menu) = FileMenu::new(l.main, &files) else {
        tell("Explorer has no menu for this. A file may be gone, or its path too long.", MB_ICONWARNING);
        return;
    };
    let m = Menu::new();
    if menu.fill(&m) {
        let entry = m.choose(l.main, at, false);
        if entry > 0 {
            menu.invoke(l.main, entry);
        }
    }
}

/// Switches the look for newer versions on or off.
fn set_updates(l: &Look, on: bool) {
    change(|s| s.updates = Some(on));
    let mut m = l.s.mail();
    m.updates = on;
    // Not asked again if that was done today: once a day holds here too.
    if !on {
        m.newer.clear();
    }
    drop(m);
    l.s.wires.news.set();
}

/// Asks once whether to look for newer versions.
pub fn ask_updates(l: &Look) {
    let text = format!(
        "Look for a new version of {NAME} once a day?\n\n{NAME} would ask github.com for the number of the newest version and tell you if there is one. It sends nothing about you or your files, and downloads and installs nothing by itself.\n\nYou can change this in the gear menu."
    );
    set_updates(l, agrees(&text, MB_ICONQUESTION));
}

/// Opens the page with the newest version in the browser.
fn open_releases(l: &Look) {
    execute(l.main, None, RELEASE_PAGE, None, false);
}

/// Remembers that it was looked for today, and tells of a newer version, once for each. While the window is hidden, only the menu says so.
pub fn take_news(l: &Look) {
    let seen = is_visible(l.main);
    let (day, newer) = {
        let m = l.s.mail();
        (m.checked, m.newer.clone())
    };
    let mut other = false;
    let news = data(|d| {
        other = std::mem::replace(&mut d.settings.checked, day) != day;
        let news = seen && !newer.is_empty() && newer != d.settings.told;
        if news {
            d.settings.told.clone_from(&newer);
        }
        news
    });
    // Now and not at the end, or it would be asked again today after a crash. If it fails, there is nothing better to do.
    if other && let Some(text) = data(|d| d.settings.text()) {
        let _ = save_settings(&l.s.dir, &text);
    }
    let text = format!("{NAME} {newer} is available. You have {VERSION}.\n\nOpen the download page?");
    if news == Some(true) && agrees(&text, MB_ICONINFORMATION) {
        open_releases(l);
    }
}

/// What the settings menu offers.
enum Set {
    Show,
    Download,
    Theme(Theme),
    Bold,
    Column(usize),
    Count,
    Forget,
    AddFolder,
    DropFolder(String),
    AddList,
    DropList(String),
    Shortcut(String),
    Drive(Volume),
    Unhide(String),
    Searches,
    Tray,
    Start,
    Updates,
    Rescan,
    Rebuild,
    Help,
    About,
    Quit,
}

/// What the menu says beside a drive.
fn drive_note(v: &Volume, followed: bool) -> String {
    match (v.net, followed) {
        (true, true) => " (network, watched)".to_owned(),
        (true, false) => " (network, updated only by F5)".to_owned(),
        _ if foreign(&v.fs) => " (experimental)".to_owned(),
        _ if v.live => String::new(),
        (_, true) => format!(" (current while {NAME} runs)"),
        _ => " (updated only by F5)".to_owned(),
    }
}

/// A menu with an entry that adds something, and the things there are.
fn list_menu(c: &mut Choices<Set>, add: (Set, &str), list: &[String], gone: fn(String) -> Set) -> Menu {
    let m = Menu::new();
    c.add(&m, add.0, add.1, false);
    if !list.is_empty() {
        m.line();
    }
    for x in list {
        c.add(&m, gone(x.clone()), &menu_text(x), true);
    }
    m
}

/// The settings menu. Returns true to quit.
pub fn gear_menu(l: &Look, from_tray: bool) -> bool {
    let s = settings();
    let (m, mut c) = (Menu::new(), Choices(vec![]));
    let theme = Menu::new();
    for (t, name) in [(Theme::System, "Same as Windows"), (Theme::Light, "Light"), (Theme::Dark, "Dark")] {
        c.add(&theme, Set::Theme(t), name, s.theme == t);
    }
    let view = Menu::new();
    c.add(&view, Set::Bold, "Bold what was searched for", s.highlight);
    view.line();
    let extra = [s.show_created, s.show_accessed, s.show_runs];
    for (i, name) in ["Date Created column", "Date Accessed column", "Times Opened column"].into_iter().enumerate() {
        c.add(&view, Set::Column(FIRST_EXTRA + i), name, extra[i]);
    }
    view.line();
    c.add(&view, Set::Count, "Count what I open", s.count_runs);
    let counted = !l.s.db().runs.is_empty();
    if counted {
        c.add(&view, Set::Forget, "Forget what I opened", false);
    }
    let folders = list_menu(&mut c, (Set::AddFolder, "Add folder…"), &s.folders, Set::DropFolder);
    let lists = list_menu(&mut c, (Set::AddList, "Add .efu file list…"), &s.lists, Set::DropList);
    let keys = Menu::new();
    c.add(&keys, Set::Shortcut(String::new()), "None", s.hotkey.is_empty());
    for key in HOTKEYS {
        c.add(&keys, Set::Shortcut(key.to_owned()), key, s.hotkey == key);
    }
    if !s.hotkey.is_empty() && !HOTKEYS.contains(&s.hotkey.as_str()) {
        // One that was written into the file.
        c.add(&keys, Set::Shortcut(s.hotkey.clone()), &s.hotkey, true);
    }
    // The list the index threads made. Asking Windows here would hang the window on a bad drive.
    let (vols, followed, newer) = {
        let m = l.s.mail();
        (m.drives.clone(), m.followed.clone(), m.newer.clone())
    };
    let drives = Menu::new();
    for v in vols {
        let label = format!("{}  {}{}", v.label, v.fs, drive_note(&v, followed.contains(&v.label)));
        let on = wanted(&v.fs, &v.label, &s.skip, &s.include);
        c.add(&drives, Set::Drive(v), &label, on);
    }
    if from_tray {
        c.add(&m, Set::Show, &format!("Show {NAME}"), false);
        m.line();
    }
    if !newer.is_empty() {
        c.add(&m, Set::Download, &format!("Download {NAME} {newer}…"), false);
        m.line();
    }
    m.sub(theme, "Theme");
    m.sub(view, "View");
    m.sub(keys, "Global shortcut");
    m.sub(drives, "Indexed drives");
    m.sub(folders, "Folders");
    m.sub(lists, "File lists (.efu)");
    if !s.hide.is_empty() {
        let hidden = Menu::new();
        for f in &s.hide {
            c.add(&hidden, Set::Unhide(f.clone()), &menu_text(f), true);
        }
        m.sub(hidden, "Hidden folders");
    }
    c.add(&m, Set::Searches, "Saved and recent searches…\tCtrl+H", false);
    c.add(&m, Set::Tray, "Keep running when closed", s.tray);
    let starting = data(|d| d.run.clone()).unwrap_or_default().is_on(KEYS);
    c.add(&m, Set::Start, "Start with Windows", starting);
    c.add(&m, Set::Updates, "Look for new versions", s.updates == Some(true));
    m.line();
    c.add(&m, Set::Rescan, "Check for changes\tF5", false);
    c.add(&m, Set::Rebuild, "Rebuild the index", false);
    m.line();
    c.add(&m, Set::Help, "Search help\tF1", false);
    c.add(&m, Set::About, &format!("About {NAME}"), false);
    m.line();
    c.add(&m, Set::Quit, "Quit", false);
    let at = if from_tray {
        // Without this the menu stays open when the user clicks elsewhere.
        to_front(l.main);
        mouse()
    } else {
        on_screen(l.main, client(l.main).r - l.px(12), l.px(46))
    };
    let Some(what) = c.ask(m, at, !from_tray) else { return false };
    if matches!(what, Set::Quit) {
        return true;
    }
    // The dpi or the theme may have changed meanwhile.
    if let Some(l) = look() {
        apply(&l, what, &s, starting, from_tray);
    }
    false
}

/// Does what was chosen. `s` are the settings as the menu showed them.
fn apply(l: &Look, what: Set, s: &Settings, starting: bool, from_tray: bool) {
    match what {
        Set::Quit => {}
        Set::Show => bring_up(l),
        Set::Download => open_releases(l),
        Set::Theme(t) => {
            change(|s| s.theme = t);
            dress(t);
        }
        Set::Bold => {
            change(|x| x.highlight = !s.highlight);
            update(|l| l.highlight = !s.highlight);
            invalidate(l.list, None, false);
        }
        Set::Column(col) => switch_column(l, col, !l.has_column(col)),
        Set::Count => change(|x| x.count_runs = !s.count_runs),
        Set::Forget => {
            if agrees("Forget how often each file was opened? This can't be undone.", MB_ICONWARNING | MB_DEFBUTTON2) {
                l.s.db().runs.clear();
                l.s.wires.dates.set();
                show_runs(l);
                ask();
            }
        }
        Set::AddFolder => {
            if let Some(f) = keep_focus(|| ask_folder(l.main, "Choose a folder to index"))
                && !change_extras(l, |s| add_folder(s, &f))
            {
                tell(&format!("{f} is in the list already, or is a whole drive. Those are under \"Indexed drives\"."), MB_ICONINFORMATION);
            }
        }
        Set::AddList => {
            if let Some(f) = keep_focus(|| ask_efu(l.main))
                && !change_extras(l, |s| add_list(s, &f))
            {
                tell(&format!("{f} is in the list already, or is no .efu file."), MB_ICONINFORMATION);
            }
        }
        Set::DropFolder(f) => _ = change_extras(l, |s| drop_from(&mut s.folders, &f)),
        Set::DropList(f) => _ = change_extras(l, |s| drop_from(&mut s.lists, &f)),
        Set::Unhide(f) => hide(l, |list| _ = drop_from(list, &f)),
        Set::Shortcut(key) => {
            if set_hotkey(l, &key) {
                change(|s| s.hotkey = key);
            } else {
                tell(&format!("Another program already uses {key}."), MB_ICONWARNING);
                set_hotkey(l, &s.hotkey);
            }
        }
        Set::Drive(v) => switch_drive(l, &v, s),
        Set::Searches => {
            if from_tray {
                bring_up(l);
            }
            saved_menu(l);
        }
        Set::Tray => keep_running(!s.tray),
        Set::Start => {
            if !data(|d| d.run.clone()).unwrap_or_default().set(!starting, KEYS) {
                tell("Windows did not accept the change.", MB_ICONWARNING);
            } else if !starting && !s.tray {
                // Started with Windows, it waits out of the way.
                keep_running(true);
            }
        }
        Set::Updates => set_updates(l, s.updates != Some(true)),
        Set::Rescan => request(l, false),
        Set::Rebuild => request(l, true),
        Set::Help => help(),
        Set::About => tell(
            &format!(
                "{NAME} {VERSION}\n\nFast, offline file name search.\nWritten in Rust. Nothing about you or your files leaves this computer."
            ),
            MB_ICONINFORMATION,
        ),
    }
}

fn drop_from(list: &mut Vec<String>, what: &str) -> bool {
    list.retain(|x| x != what);
    true
}

/// Changes the folders and lists, and tells the thread that has them.
fn change_extras(l: &Look, f: impl FnOnce(&mut Settings) -> bool) -> bool {
    let done = data(|d| f(&mut d.settings)).unwrap_or_default();
    if done {
        l.s.set_extras(&settings());
    }
    done
}

fn keep_running(on: bool) {
    change(|s| s.tray = on);
    set_tray(on);
}

/// Shows or takes away one of the last three columns.
fn switch_column(l: &Look, col: usize, on: bool) {
    change(|s| match col {
        5 => s.show_created = on,
        6 => s.show_accessed = on,
        _ => s.show_runs = on,
    });
    update(|l| l.extra[col - FIRST_EXTRA] = on);
    // Nobody could tell the order by a column that is not there.
    if !on && l.sort == col {
        sort_by(0, false);
    }
    list_set_width(l.list, col, if on { l.px(extra_width(col)) } else { 0 });
    if on {
        make_room(l);
    }
    data(Data::forget_row);
    invalidate(l.list, None, false);
}

/// Narrows the paths so that a column that was switched on isn't past the edge of the window.
fn make_room(l: &Look) {
    let past = (0..HEADS.len()).map(|i| list_width(l.list, i)).sum::<i32>() - client(l.list).r;
    let (path, least) = (list_width(l.list, 1), l.px(160));
    if past > 0 && path > least {
        list_set_width(l.list, 1, (path - past).max(least));
    }
}

/// Switches a drive on or off. Only Yes switches an experimental one on; No is the default.
fn switch_drive(l: &Look, v: &Volume, s: &Settings) {
    let on = !wanted(&v.fs, &v.label, &s.skip, &s.include);
    let asks = on && foreign(&v.fs);
    let label = &v.label;
    let last = format!("Yes switches {label} on. If it has no saved index, it is scanned once now.");
    let text = if v.net {
        format!(
            "Index the network drive {label}?\n\nEvery folder on it is listed over the network, which can take a while. After that the server tells about changes while {NAME} runs; F5 brings it up to date otherwise.\n\n{last}"
        )
    } else {
        format!(
            "Index {label} anyway? This is experimental.\n\nWindows can't read this file system by itself and depends on another driver. With the WinBtrfs driver, a full scan was measured to take about 1 KB of system memory for every folder, and Windows gives it back only when it restarts.\n\n{last}"
        )
    };
    if asks && !agrees(&text, MB_ICONWARNING | MB_DEFBUTTON2) {
        return;
    }
    change(|s| s.set_drive(&v.fs, label, on));
    let s = settings();
    l.s.leave_out(&s.skip, &s.include, asks.then(|| Yes { label: label.clone(), serial: v.serial, first: true }));
}

pub fn help() {
    let main = look().map(|l| l.main).unwrap_or_default();
    keep_focus(|| message_box(main, HELP, &format!("Searching with {NAME}"), MB_OK));
}

/// Asks the index threads to check drives without a journal, or with `rebuild` to index every drive again. Experimental drives, where that can
/// cost memory for good, are scanned only if the user agrees.
pub fn request(l: &Look, rebuild: bool) {
    let s = settings();
    // Before the index threads have listed the drives nothing is named, so nothing experimental is scanned.
    let mut dear = l.s.mail().drives.clone();
    dear.retain(|v| foreign(&v.fs) && wanted(&v.fs, &v.label, &s.skip, &s.include));
    let agreed = !dear.is_empty()
        && {
            let names = dear.iter().map(|v| v.label.as_str()).collect::<Vec<_>>().join(", ");
            let why = if dear.iter().any(|v| !v.net) {
                let which = if dear.len() == 1 { "this drive" } else { "all of these drives" };
                format!(
                    "Windows can't read {which} by itself. With the WinBtrfs driver, a full scan takes about 1 KB of system memory for every folder, and Windows gives it back only when it restarts."
                )
            } else {
                "Every folder is listed over the network, which can take a while.".to_owned()
            };
            let text =
                format!("Scan {names} too?\n\n{why}\n\nNo leaves {names} as it was at the last scan and goes on with the other drives.");
            agrees(&text, MB_ICONWARNING | MB_DEFBUTTON2)
        };
    let mut m = l.s.mail();
    if rebuild {
        m.rebuilds += 1;
    } else {
        m.rescans += 1;
    }
    if agreed {
        m.yes.extend(dear.into_iter().map(|v| Yes { label: v.label, serial: v.serial, first: false }));
    }
    drop(m);
    l.s.wake();
}

/// Registers the global shortcut; an empty one only removes the old.
pub fn set_hotkey(l: &Look, text: &str) -> bool {
    let key = hotkey(text);
    set_shortcut(l.main, key) && (text.is_empty() || key.is_some())
}

/// Adds or removes the icon in the notification area.
pub fn set_tray(on: bool) {
    if let Some(l) = look() {
        set_tray_icon(l.main, on, l.px(16), NAME, M_TRAY);
        update(|l| l.tray = on);
    }
}

/// Has the question about new versions asked once the window is up.
pub fn ask_updates_soon(l: &Look) {
    post(l.main, M_NEWS, 1, 0);
}
