//! Starts the threads and the window, and handles the keyboard.

use crate::files::*;
use crate::indexer::Indexer;
use crate::menus::*;
use crate::names::{folder_key, split_path, start_line};
use crate::save::save_list;
use crate::settings::Settings;
use crate::shared::*;
use crate::start::Start;
use crate::text::*;
use crate::ui::*;
use crate::win::*;
use crate::{search, tasks};
use seekling_engine::digest;
use std::path::{Path, absolute};
use std::process::ExitCode;
use std::thread::{Builder, JoinHandle};
use std::{env, fs};

/// Where the index and settings live: `--data`, or a `data` folder beside a portable copy, or the user's own local application data.
fn data_dir(args: &[String], exe: &str) -> String {
    let given = args.iter().skip_while(|a| *a != "--data").nth(1);
    let home = split_path(exe).0;
    let own = || env::var_os("LOCALAPPDATA").map(|p| format!("{}\\{NAME}", p.to_string_lossy()));
    match given {
        Some(dir) => dir.clone(),
        None if Path::new(home).join("portable.txt").exists() => format!("{home}\\data"),
        None => own().unwrap_or_else(|| format!("{home}\\data")),
    }
}

/// The folder as one full path, so that naming it from elsewhere gives the same instance.
pub fn full_path(path: &str) -> String {
    absolute(path).map_or_else(|_| path.to_owned(), |p| p.to_string_lossy().into_owned())
}

/// Makes this the one instance of its data folder, or shows the one there is and returns the exit code. A first instance has no window while
/// it starts, or while it saves on its way out, so the window alone says too little. The mutex is held until the process ends, when everything
/// is saved. When Windows itself starts a second one (`quiet`), that ends without showing anything.
fn claim(class: &str, quiet: bool) -> Option<ExitCode> {
    let held = Mutex::new(&format!("Local\\{class}"));
    for _ in 0..100 {
        let got = held.wait(100);
        // Also one of a version that had no mutex.
        if let Some(other) = find_window(class) {
            if !quiet {
                allow_foreground();
                post(other, M_SHOW, 0, 0);
            }
            return Some(ExitCode::SUCCESS);
        }
        match got {
            Held::Yes => return None,
            Held::No => {}
            // It took no time.
            Held::Failed => std::thread::sleep(std::time::Duration::from_millis(100)),
        }
    }
    if !quiet {
        complain(&format!("{NAME} is already running but does not answer."));
    }
    Some(ExitCode::FAILURE)
}

/// Says what went wrong while there is no window.
fn complain(text: &str) {
    message_box(Hwnd::default(), text, NAME, MB_ICONERROR);
}

/// The column to sort by, which has to be there.
fn sort_of(s: &Settings) -> usize {
    match s.sort {
        5 if !s.show_created => 0,
        6 if !s.show_accessed => 0,
        7 if !s.show_runs => 0,
        n => n,
    }
}

/// Fills the window with everything in it.
fn build(main: Hwnd, shared: &'static Shared, s: &Settings) -> Look {
    // Sizes are divided by it.
    let dpi = dpi_of(main).max(48);
    let add = |kind, id, text: &str| create_control(main, kind, id, text);
    add(Control::Label, 0, "Search");
    let edit = add(Control::Edit, ID_EDIT, "");
    limit_text(edit, 1000);
    set_hint(edit, "Search files and folders");
    let pills = std::array::from_fn(|i| add(Control::Button, ID_PILL + i, &pill_name(i, i == 0)));
    let gear = add(Control::Button, ID_GEAR, "Settings");
    add(Control::Label, 0, "Results");
    let list = add(Control::List, ID_LIST, "Results");
    list_setup(list);
    let (left, right) = (add(Control::Left, ID_LEFT, ""), add(Control::Right, ID_RIGHT, ""));
    let images = system_icons();
    let l = Look {
        s: shared,
        main,
        edit,
        list,
        header: list_header(list),
        gear,
        left,
        right,
        pills,
        widths: [0; FILTERS.len()],
        dpi,
        paint: Paint::default(),
        images,
        filter: 0,
        sort: sort_of(s),
        desc: s.desc,
        tray: false,
        highlight: s.highlight,
        extra: [s.show_created, s.show_accessed, s.show_runs],
    };
    for (i, title) in HEADS.iter().enumerate() {
        let width = match s.cols.get(i) {
            Some(&w) => w,
            None if l.has_column(i) => extra_width(i),
            None => 0,
        };
        list_add_column(list, i, title, l.px(width), is_number(i));
    }
    list_set_icons(list, images);
    l
}

/// Handles a key before the focused control sees it. False lets the control have it.
fn key(l: &Look, m: &Msg) -> bool {
    let (in_edit, in_list) = (m.window() == l.edit, m.window() == l.list);
    let w = m.w();
    if m.kind() == WM_CHAR {
        // Typing in the list goes on in the search box.
        // AltGr counts as Ctrl and Alt.
        if in_list && w > 32 && (!held(VK_CONTROL) || held(VK_MENU)) {
            focus(l.edit);
            cursor_to_end(l.edit);
            post(l.edit, WM_CHAR, w, m.l());
            return true;
        }
        // Ctrl+Backspace and friends would put a box character in the text.
        return in_edit && (w == 127 || w == 10);
    }
    if m.kind() != WM_KEYDOWN && m.kind() != WM_SYSKEYDOWN {
        return false;
    }
    let (ctrl, shift, alt) = (held(VK_CONTROL), held(VK_SHIFT), held(VK_MENU));
    let on_button = m.window() == l.gear || l.pills.contains(&m.window());
    let letter = u8::try_from(w).unwrap_or(0);
    match w as u16 {
        VK_F3 if !alt => search_box(l),
        VK_RETURN if alt => properties(l, !in_list),
        VK_RETURN if ctrl => reveal_selected(l, !in_list),
        VK_RETURN if in_edit => open_when_ready(l),
        VK_RETURN if in_list => open_selected(l, false),
        VK_RETURN if on_button => press(m.window()),
        VK_ESCAPE if in_edit => set_text(l.edit, ""),
        VK_ESCAPE => focus(l.edit),
        VK_DOWN | VK_NEXT if in_edit => {
            focus(l.list);
            if list_selected_count(l.list) == 0 {
                focus_row(l.list, 0);
            }
        }
        VK_UP if in_list && !shift && list_next(l.list, None, FOCUSED).unwrap_or(0) == 0 => focus(l.edit),
        VK_DELETE if in_list && !ctrl && !alt => delete_selected(l, shift),
        VK_F1 | VK_F2 | VK_F5 if ctrl || shift || alt => return false,
        VK_F2 if in_list => start_rename(l),
        VK_F5 => request(l, false),
        VK_F1 => help(),
        _ if !ctrl => return false,
        _ => match letter {
            b'F' | b'L' if !alt => search_box(l),
            b'C' if in_list && !alt && shift => copy_text(l, false),
            b'C' if in_list && !alt => copy_files(l, false),
            b'X' if in_list && !alt => copy_files(l, true),
            b'A' if in_list && !alt => list_set_state(l.list, None, SELECTED, SELECTED),
            b'1'..=b'8' if !alt => set_filter(usize::from(letter - b'1')),
            b'H' if !alt => saved_menu(l),
            b'S' if !alt && !shift => save_list(l),
            _ => return false,
        },
    }
    true
}

/// Goes to the search box with everything in it selected.
fn search_box(l: &Look) {
    focus(l.edit);
    select_text(l.edit, 0, -1);
}

/// Handles messages until the window is gone.
fn pump(main: Hwnd) {
    while let Some(m) = Msg::next() {
        let Some(l) = &look() else { return };
        let ours = m.window() == main;
        match m.kind() {
            // 2 is for Enter in the search box.
            M_MENU if ours && m.w() > 0 => open_selected(l, m.w() == 2),
            M_MENU if ours => result_menu(l, m.l()),
            M_GEAR | M_TRAY_MENU if ours => {
                if gear_menu(l, m.kind() == M_TRAY_MENU) {
                    destroy(main);
                }
            }
            M_NEWS if ours && m.w() == 1 => ask_updates(l),
            M_NEWS if ours => take_news(l),
            M_DRAG if ours => drag_selected(l),
            // The box a name is edited in handles Enter and Escape itself.
            WM_KEYFIRST..=WM_KEYLAST if !m.window().is_none() && list_edit_box(l.list) == m.window() => m.dispatch(),
            _ if key(l, &m) => {}
            WM_KEYDOWN if m.w() == usize::from(VK_TAB) && m.moves_focus(main) => {}
            _ => m.dispatch(),
        }
        // After any message, because a menu or a question that was open may have taken the one meant for this.
        finish_rename(l);
        // Dragging and starting files run message loops of their own. One of those may have closed the window and taken the message that ends
        // this loop, and the program would go on without a window.
        if !is_window(main) {
            return;
        }
    }
}

/// Starts a thread that ends the program if it panics.
fn thread(name: &str, s: &'static Shared, f: impl FnOnce(&Shared) + Send + 'static) -> std::io::Result<JoinHandle<()>> {
    Builder::new().name(name.to_owned()).spawn(move || {
        let _end = EndOnPanic;
        f(s);
    })
}

fn threads(s: &'static Shared) -> std::io::Result<Vec<JoinHandle<()>>> {
    Ok(vec![
        thread("search", s, search::searcher)?,
        thread("journals", s, |s| Indexer { s, slow: false }.run())?,
        thread("folders", s, |s| Indexer { s, slow: true }.run())?,
        thread("news", s, tasks::updater)?,
        thread("dates", s, tasks::dater)?,
    ])
}

pub fn run() -> ExitCode {
    seekling_native::harden();
    let args: Vec<String> = env::args_os().skip(1).map(|a| a.to_string_lossy().into_owned()).collect();
    let has = |what: &str| args.iter().any(|a| a == what);
    let exe = env::current_exe().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
    let dir = full_path(&data_dir(&args, &exe));
    let quiet = has("--hidden");
    // One window per data folder: a second start shows the first.
    let class = format!("{NAME}-{:016x}", digest(folder_key(&dir).as_bytes(), 0));
    if let Some(code) = claim(&class, quiet) {
        return code;
    }
    if fs::create_dir_all(&dir).is_err() {
        complain(&format!("{NAME} can't use its data folder:\n{dir}"));
        return ExitCode::FAILURE;
    }
    let s = Settings::parse(&tasks::load_settings(&dir));
    let _ole = Ole::new();
    init_controls();
    let dpi = system_dpi();
    let place = (s.w > 0).then_some(Rect { l: s.x, t: s.y, r: s.x + s.w, b: s.y + s.h });
    let main = create_main(&class, NAME, dpi, place, (1080 * dpi / 96, 680 * dpi / 96));
    if main.is_none() {
        complain(&format!("{NAME} could not open its window."));
        return ExitCode::FAILURE;
    }
    let mut db = Db::new(vec![]);
    db.runs = tasks::load_runs(&dir);
    db.set_hidden(&s.hide);
    let mail = Mail {
        // Started in the notification area, nobody is looking until the window is asked for.
        visible: !quiet,
        skip: s.skip.clone(),
        include: s.include.clone(),
        folders: s.folders.clone(),
        lists: s.lists.clone(),
        updates: s.updates == Some(true),
        checked: s.checked,
        ..Mail::default()
    };
    let shared: &'static Shared = match Shared::new(db, mail, main, &dir) {
        // It is there until the program ends, and so are the threads that look at it.
        Ok(shared) => Box::leak(Box::new(shared)),
        Err(e) => {
            complain(&format!("{NAME} could not start: {e}"));
            return ExitCode::FAILURE;
        }
    };
    // Copies with a data folder of their own start with Windows side by side.
    let own = has("--data") || dir != full_path(&data_dir(&[], &exe));
    let start = Start { name: if own { class } else { NAME.to_owned() }, line: start_line(&exe, own.then_some(&dir)) };
    let l = build(main, shared, &s);
    begin(l, Data::new(s.clone(), start));
    watch_list(l.list);
    fonts();
    dress(s.theme);
    layout();
    if !s.hotkey.is_empty() {
        set_hotkey(&l, &s.hotkey);
    }
    let threads = match threads(shared) {
        Ok(threads) => threads,
        Err(e) => {
            complain(&format!("{NAME} could not start: {e}"));
            return ExitCode::FAILURE;
        }
    };
    if s.tray {
        set_tray(true);
    }
    if !quiet {
        show(main, if s.max { SW_MAXIMIZE } else { SW_SHOW });
        focus(l.edit);
    } else if !s.tray {
        // Without the icon the window waits as a button in the taskbar.
        show(main, SW_SHOWMINNOACTIVE);
    }
    ask();
    // Not in a copy with a data folder of its own, which is for tests and tries. The gear menu has the switch there too.
    if !quiet && !own && s.updates.is_none() {
        ask_updates_soon(&l);
    }
    pump(main);
    shared.quit_all();
    for t in threads {
        // One that panicked has ended the program.
        let _ = t.join();
    }
    if tasks::save_settings(&dir, &settings().text()).is_ok() { ExitCode::SUCCESS } else { ExitCode::FAILURE }
}
