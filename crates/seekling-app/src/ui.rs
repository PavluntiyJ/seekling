//! The window: layout, painting, and what is done about each message.
//!
//! Windows calls back while another call is still running, so nothing stays borrowed or locked across a call that can do that. `Look`
//! is copied out, and `data` is only for short work without calls that send messages.

use crate::files::{keep_focus, open_selected};
use crate::names::{elsewhere, ext_of, shown, split_path};
use crate::rows::{MOST_KEPT, clicked, find_rows, keep_kind, new_rows, pieces, time_text};
use crate::settings::{Settings, Theme};
use crate::shared::*;
use crate::start::Start;
use crate::text::{FILTERS, HEADS, grouped, pill_name, size_text};
use crate::win::*;
use seekling_engine::SortBy;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::sync::atomic::Ordering::Relaxed;
use std::time::Duration;

pub const M_MENU: u32 = 0x8003;
pub const M_GEAR: u32 = 0x8004;
pub const M_TRAY: u32 = 0x8005;
pub const M_SHOW: u32 = 0x8006;
pub const M_TRAY_MENU: u32 = 0x8007;
pub const M_DRAG: u32 = 0x8008;
pub const M_RENAME: u32 = 0x8009;

pub const ID_EDIT: usize = 1;
pub const ID_LIST: usize = 2;
pub const ID_GEAR: usize = 3;
pub const ID_LEFT: usize = 4;
pub const ID_RIGHT: usize = 5;
pub const ID_PILL: usize = 10;

/// Handles, sizes and colours. Plain values, so whoever works with them has a copy.
#[derive(Clone, Copy)]
pub struct Look {
    pub s: &'static Shared,
    pub main: Hwnd,
    pub edit: Hwnd,
    pub list: Hwnd,
    pub header: Hwnd,
    pub gear: Hwnd,
    /// The two ends of the status bar.
    pub left: Hwnd,
    pub right: Hwnd,
    pub pills: [Hwnd; FILTERS.len()],
    pub widths: [i32; FILTERS.len()],
    pub dpi: i32,
    pub paint: Paint,
    pub images: Images,
    pub filter: usize,
    pub sort: usize,
    pub desc: bool,
    pub tray: bool,
    pub highlight: bool,
    /// Whether the last three columns are there: created, accessed and opened.
    pub extra: [bool; 3],
}

/// What is drawn with.
#[derive(Clone, Copy, Default)]
pub struct Paint {
    dark: bool,
    accent: u32,
    on_accent: u32,
    red: u32,
    back: u32,
    panel: u32,
    field: u32,
    border: u32,
    hover: u32,
    text: u32,
    dim: u32,
    b_field: Obj,
    b_back: Obj,
    font: Obj,
    bold: Obj,
    big: Obj,
    icon: Obj,
}

impl Look {
    /// A size at 96 dpi as one on this screen.
    pub fn px(&self, n: i32) -> i32 {
        n * self.dpi / 96
    }
    /// Whether there is such a column. Others than the last three always are.
    pub fn has_column(&self, col: usize) -> bool {
        col < 5 || self.extra.get(col - 5) == Some(&true)
    }
    /// The search box.
    fn field(&self, w: i32) -> Rect {
        Rect { l: self.px(12), t: self.px(8), r: w - self.px(54), b: self.px(44) }
    }
    fn top(&self) -> i32 {
        self.px(88)
    }
    fn foot(&self) -> i32 {
        self.px(26)
    }
}

/// The first of the columns that can be switched off.
pub const FIRST_EXTRA: usize = 5;

/// How wide a column that can be switched off is at 96 dpi.
pub fn extra_width(col: usize) -> i32 {
    if col == 7 { 70 } else { 126 }
}

/// One row as text, for each column.
#[derive(Default)]
struct Row {
    item: usize,
    text: [String; HEADS.len()],
    icon: Option<i32>,
}

/// What only the window knows.
pub struct Data {
    pub found: Found,
    /// The row that was last asked for.
    row: Option<Row>,
    /// The status bar's texts.
    said: [String; 2],
    /// Enter was pressed before the results for the typed text arrived.
    enter: bool,
    /// Icon and type name by extension; folders are under `/`.
    kinds: HashMap<String, (i32, String)>,
    pub settings: Settings,
    /// What starts the program with Windows, if the user wants that.
    pub run: Start,
    /// The file whose name is being edited, by its path: the list may change under the box. New results wait until it is done.
    pub editing: Option<String>,
    /// A file to rename and the name that was typed for it.
    pub renamed: Option<(String, String)>,
    /// Searches whose results were used, the latest first.
    pub recent: Vec<String>,
    /// The other dates of rows on screen, or zeros while they are asked for. `screen` goes up when rows get new numbers.
    dates: HashMap<usize, (u32, u32)>,
    screen: u64,
    /// The rows that came after everything was selected and were left out of that, in order. Only a refresh knows them.
    left_out: Vec<usize>,
}

impl Data {
    pub fn new(settings: Settings, run: Start) -> Data {
        Data {
            found: Found::default(),
            row: None,
            said: Default::default(),
            enter: false,
            kinds: HashMap::new(),
            settings,
            run,
            editing: None,
            renamed: None,
            recent: vec![],
            dates: HashMap::new(),
            screen: 0,
            left_out: vec![],
        }
    }
    /// Has the rows read again.
    pub fn forget_row(&mut self) {
        self.row = None;
    }
}

/// How many rows keep their dates.
const MAX_DATES: usize = 4096;

thread_local! {
    static LOOK: Cell<Option<Look>> = const { Cell::new(None) };
    static DATA: RefCell<Option<Data>> = const { RefCell::new(None) };
}

pub fn look() -> Option<Look> {
    LOOK.get()
}

/// Fills the window, whose parts have all been created.
pub fn begin(l: Look, d: Data) {
    DATA.set(Some(d));
    LOOK.set(Some(l));
}

/// Changes how the window looks. Nothing is written back that a caller read before a menu was open: the dpi or the theme may have
/// changed meanwhile, and the old fonts and brushes are gone.
pub fn update(f: impl FnOnce(&mut Look)) {
    if let Some(mut l) = LOOK.get() {
        f(&mut l);
        LOOK.set(Some(l));
    }
}

/// Works with the window's data. Nothing while somebody further out is doing that.
pub fn data<T>(f: impl FnOnce(&mut Data) -> T) -> Option<T> {
    DATA.with(|d| d.try_borrow_mut().ok()?.as_mut().map(f))
}

pub fn settings() -> Settings {
    data(|d| d.settings.clone()).unwrap_or_default()
}

/// Colours for the current theme. They are numbers with blue first.
fn colors(p: &mut Paint, theme: Theme) {
    if high_contrast() {
        // Window, its text, and the highlight. Greyed text would mean something is switched off.
        let (back, text) = (system_color(COLOR_WINDOW), system_color(COLOR_WINDOWTEXT));
        (p.back, p.panel, p.field, p.hover) = (back, back, back, back);
        (p.text, p.dim, p.red, p.border) = (text, text, text, text);
        (p.accent, p.on_accent) = (system_color(COLOR_HIGHLIGHT), system_color(COLOR_HIGHLIGHTTEXT));
        p.dark = false;
        return;
    }
    let themes = r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize";
    p.dark = match theme {
        Theme::Dark => true,
        Theme::Light => false,
        Theme::System => registry_number(themes, "AppsUseLightTheme") == Some(0),
    };
    p.accent = registry_number(r"Software\Microsoft\Windows\DWM", "AccentColor").unwrap_or(0xFFD4_7800) & 0xFF_FFFF;
    [p.back, p.panel, p.field, p.border, p.hover, p.text, p.dim, p.red] = if p.dark {
        [0x202020, 0x191919, 0x2D2D2D, 0x454545, 0x383838, 0xFFFFFF, 0xA6A6A6, 0xA4A4FF]
    } else {
        [0xF3F3F3, 0xFFFFFF, 0xFFFFFF, 0xD6D6D6, 0xE6E6E6, 0x1B1B1B, 0x616161, 0x1C2BC4]
    };
    p.on_accent = on_accent(p.accent);
}

/// Black or white, whichever reads better on the accent colour.
fn on_accent(c: u32) -> u32 {
    let light = (c & 255) * 299 + (c >> 8 & 255) * 587 + (c >> 16 & 255) * 114;
    if light > 140_000 { 0 } else { 0xFFFFFF }
}

/// Puts a new object in place of an old one, and gives back the old one to be deleted, once nothing holds it any more. If Windows couldn't
/// make another, the old one stays.
fn renew(place: &mut Obj, made: Obj) -> Obj {
    if made.is_none() { made } else { std::mem::replace(place, made) }
}

/// Gives the native parts the theme's colours.
pub fn dress(theme: Theme) {
    let mut old = [Obj::default(); 2];
    update(|l| {
        let p = &mut l.paint;
        colors(p, theme);
        old = [renew(&mut p.b_field, brush(p.field)), renew(&mut p.b_back, brush(p.back))];
    });
    old.into_iter().for_each(delete);
    let Some(l) = look() else { return };
    let p = &l.paint;
    set_frame(l.main, p.dark);
    set_theme(l.list, if p.dark { "DarkMode_Explorer" } else { "Explorer" });
    set_theme(l.header, if p.dark { "DarkMode_ItemsView" } else { "ItemsView" });
    list_set_colors(l.list, p.panel, p.text);
    for h in [l.main, l.list, l.edit, l.gear, l.left, l.right].into_iter().chain(l.pills) {
        invalidate(h, None, true);
    }
}

/// Fonts for the current dpi, and the widths that depend on them.
pub fn fonts() {
    let mut old = [Obj::default(); 4];
    update(|l| {
        let (small, big) = (l.px(12), l.px(15));
        let p = &mut l.paint;
        old = [
            renew(&mut p.font, font(small, 400, "Segoe UI")),
            renew(&mut p.bold, font(small, 700, "Segoe UI")),
            renew(&mut p.big, font(big, 400, "Segoe UI")),
            renew(&mut p.icon, font(big, 400, "Segoe Fluent Icons")),
        ];
        let font = p.font;
        let width = |text: &str| measure(|dc| dc.with_font(font, || dc.extent(&text.encode_utf16().collect::<Vec<_>>()).0));
        l.widths = FILTERS.map(|f| width(f.0) + l.px(22));
    });
    let Some(l) = look() else { return };
    set_font(l.edit, l.paint.big);
    // The list passes its font on to its header.
    for h in [l.list, l.left, l.right] {
        set_font(h, l.paint.font);
    }
    old.into_iter().for_each(delete);
    list_set_height(l.list, l.px(24));
}

pub fn layout() {
    let Some(l) = look() else { return };
    let r = client(l.main);
    let f = l.field(r.r);
    place(l.edit, f.l + l.px(38), f.t + l.px(8), (f.w() - l.px(50)).max(10), l.px(21), None);
    place(l.gear, r.r - l.px(46), f.t + l.px(1), l.px(34), l.px(34), None);
    let mut x = f.l;
    for (&h, &w) in l.pills.iter().zip(&l.widths) {
        place(h, x, l.px(52), w, l.px(28), Some(x + w <= r.r - l.px(12)));
        x += w + l.px(6);
    }
    let (top, foot, pad) = (l.top(), l.foot(), l.px(12));
    place(l.list, 0, top, r.r, (r.b - top - foot).max(0), None);
    let half = (r.r - pad * 3) * 11 / 20;
    place(l.left, pad, r.b - foot, half, foot, None);
    place(l.right, pad * 2 + half, r.b - foot, r.r - pad * 3 - half, foot, None);
    invalidate(l.main, None, false);
}

/// A colour between two: all of the first at 0, all of the second at 256.
fn mix(a: u32, b: u32, t: u32) -> u32 {
    let part = |s: u32| ((a >> s & 255) * (256 - t) + (b >> s & 255) * t) >> 8 << s;
    part(0) | part(8) | part(16)
}

/// How much of a pixel lies inside an edge `d` pixels away, from 0 to 256.
fn cover(d: f64) -> u32 {
    ((0.5 - d) * 256.0).clamp(0.0, 256.0) as u32
}

/// A filled rounded rectangle with smooth edges and a border of one pixel over a flat background.
fn round(dc: Dc, r: Rect, radius: i32, fill: u32, border: u32, under: u32) {
    let (w, h) = (r.w(), r.h());
    if w <= 0 || h <= 0 || w > 16384 || h > 1024 {
        return;
    }
    let radius = f64::from(radius);
    // How far a pixel is past the straight part of an edge.
    let past = |at: i32, size: i32| (f64::from(at) + 0.5 - f64::from(size) / 2.0).abs() - (f64::from(size) / 2.0 - radius);
    let mut px = Vec::with_capacity(w as usize * h as usize * 4);
    for y in 0..h {
        for x in 0..w {
            let (dx, dy) = (past(x, w), past(y, h));
            let d = dx.max(0.0).hypot(dy.max(0.0)) + dx.max(dy).min(0.0) - radius;
            let [red, green, blue, _] = mix(mix(under, border, cover(d)), fill, cover(d + 1.0)).to_le_bytes();
            px.extend([blue, green, red, 0]);
        }
    }
    dc.pixels(r, &px);
}

fn draw(l: &Look, dc: Dc) {
    let r = client(l.main);
    let p = &l.paint;
    let active = focused() == l.edit;
    dc.buffered(r.r, l.top(), |mem| {
        mem.flat(Rect { b: l.top(), ..r }, p.back);
        let f = l.field(r.r);
        round(mem, f, l.px(5), p.field, p.border, p.back);
        if active {
            mem.flat(Rect { l: f.l + l.px(3), t: f.b - l.px(2), r: f.r - l.px(3), b: f.b }, p.accent);
        }
        mem.write(p.icon, p.dim, "\u{E721}", Rect { l: f.l + l.px(12), r: f.l + l.px(36), ..f }, 0);
    });
    dc.flat(Rect { t: r.b - l.foot(), ..r }, p.back);
}

/// The two ends of the status bar, and whether the left one is an error.
fn status(l: &Look) -> ([String; 2], bool) {
    let (note, files, reading) = {
        let m = l.s.mail();
        let note = m.notes.iter().find(|n| !n.is_empty());
        (note.cloned().unwrap_or_default(), m.files, m.reading)
    };
    let right = if note.is_empty() && files > 0 { format!("{} files indexed", grouped(files)) } else { note };
    data(|d| {
        let f = &d.found;
        let left = if reading {
            "Asking the disk…".to_owned()
        } else if !f.error.is_empty() {
            f.error.clone()
        } else if f.mine == 0 {
            String::new()
        } else {
            let (n, us) = (f.rows.len(), f.took.as_micros());
            let what = if n == 1 { "result" } else { "results" };
            format!("{} {what}   ·   {}.{} ms", grouped(n), us / 1000, us / 100 % 10)
        };
        ([left, right], !f.error.is_empty())
    })
    .unwrap_or_default()
}

/// Shows the current status, if it is news.
fn show_status(l: &Look) {
    let (now, _) = status(l);
    let news = data(|d| {
        let news = [d.said[0] != now[0], d.said[1] != now[1]];
        d.said.clone_from(&now);
        news
    });
    for ((h, text), new) in [l.left, l.right].into_iter().zip(&now).zip(news.unwrap_or_default()) {
        if new {
            set_text(h, text);
        }
    }
}

/// Draws a filter button or the settings button.
fn draw_button(l: &Look, b: &Button) {
    let (p, r) = (&l.paint, b.rect);
    if b.id == ID_GEAR {
        let fill = if b.down { p.hover } else { p.back };
        round(b.dc, r, l.px(5), fill, if b.focus { p.text } else { fill }, p.back);
        b.dc.write(p.icon, p.text, "\u{E713}", r, DT_CENTER);
    } else if let Some(k) = pill(b.id) {
        let on = k == l.filter;
        let fill = if on {
            p.accent
        } else if b.down {
            p.hover
        } else {
            p.field
        };
        let border = if b.focus {
            p.text
        } else if on {
            p.accent
        } else {
            p.border
        };
        round(b.dc, r, r.h() / 2, fill, border, p.back);
        b.dc.write(p.font, if on { p.on_accent } else { p.text }, FILTERS[k].0, r, DT_CENTER);
    }
}

/// The filter that a control stands for.
fn pill(id: usize) -> Option<usize> {
    id.checked_sub(ID_PILL).filter(|&k| k < FILTERS.len())
}

/// Sends the current query to the search thread.
pub fn ask() {
    let Some(l) = look() else { return };
    let text = text_of(l.edit);
    let sort = match l.sort {
        1 => SortBy::Path,
        2 => SortBy::Size,
        4 => SortBy::Date,
        // Type sorts like name: rows with one extension are a filter away.
        _ => SortBy::Name,
    };
    let by = match l.sort {
        5 => Some(ByDisk::Created),
        6 => Some(ByDisk::Accessed),
        _ => None,
    };
    let own = data(|d| {
        d.enter = false;
        d.settings.own.clone()
    });
    let mine = l.s.stamp.fetch_add(1, Relaxed) + 1;
    let ask =
        Ask { text, filter: l.filter, sort, desc: l.desc, mine, own: own.unwrap_or_default(), by, by_runs: l.sort == 7, ..Ask::default() };
    l.s.mail().ask = Some(ask);
    l.s.wires.find.set();
}

/// How the list changes for a new answer.
struct Plan {
    rows: usize,
    /// The same search as before.
    again: bool,
    /// Every row was selected, but for those that came later. These rows came later, and nobody has chosen them.
    all: Option<Vec<usize>>,
    keep: Vec<usize>,
    focus: Option<usize>,
    open: bool,
}

/// Selects one row only, or none, and has the arrow keys go on from it.
pub fn focus_row(list: Hwnd, i: usize) {
    list_set_state(list, None, 0, SELECTED | FOCUSED);
    list_set_state(list, Some(i), SELECTED | FOCUSED, SELECTED | FOCUSED);
    list_scroll_to(list, i);
}

/// Takes the search thread's answer. A refresh keeps the selection and scroll position.
fn show_found(l: &Look) {
    let count = list_selected_count(l.list);
    let (total, left_out) = data(|d| (d.found.rows.len(), d.left_out.clone())).unwrap_or_default();
    // Everything but the rows that came later. The user may have changed that since.
    let but_new = count > 0 && count + left_out.len() == total && !left_out.iter().any(|&i| list_is_selected(l.list, i));
    // All or none: with a part of them kept, the next command would leave files out without a word.
    let picked = if count <= MOST_KEPT { list_selected(l.list, count) } else { vec![] };
    let was = list_next(l.list, None, FOCUSED);
    let plan = data(|d| {
        // `finish_rename` asks again.
        if d.editing.is_some() {
            return None;
        }
        let f = l.s.mail().found.take()?;
        let again = f.again && f.age == d.found.age;
        let now = |id: u32| {
            let (v, r) = locate(&d.found.bases, id);
            Some((f.bases.get(v)? + r) as u32)
        };
        let all = if again && but_new && total == d.found.rows.len() {
            let chosen = d.found.rows.iter().enumerate().filter(|(i, _)| left_out.binary_search(i).is_err());
            new_rows(&f.rows, chosen.filter_map(|(_, &id)| now(id)), MOST_KEPT)
        } else {
            None
        };
        let (mut keep, mut focus) = (vec![], None);
        if again && (!picked.is_empty() || was.is_some()) {
            let same = |i: usize| now(*d.found.rows.get(i)?);
            // With everything selected only the focus is looked for.
            let each = if all.is_none() { &picked[..] } else { &[] };
            let mut ids: Vec<u32> = each.iter().filter_map(|&i| same(i)).collect();
            let mut id = was.and_then(same);
            // Deleted files are in no result, and looking for one would go through all of it.
            let x = l.s.db();
            ids.retain(|&id| !x.gone(f.age, &f.bases, id));
            id = id.filter(|&id| !x.gone(f.age, &f.bases, id));
            drop(x);
            (keep, focus) = find_rows(&f.rows, &ids, id);
        }
        let open = d.enter && f.mine == l.s.stamp.load(Relaxed);
        d.enter &= !open;
        d.dates.clear();
        d.screen += 1;
        d.row = None;
        let rows = f.rows.len();
        d.found = f;
        d.left_out = all.clone().unwrap_or_default();
        Some(Plan { rows, again, all, keep, focus, open })
    });
    let Some(plan) = plan else {
        // Busy with something further out: take the answer once that is over.
        post(l.main, M_FOUND, 0, 0);
        return;
    };
    let Some(p) = plan else { return };
    list_set_count(l.list, p.rows, p.again);
    list_set_state(l.list, None, 0, SELECTED | FOCUSED);
    let set = |i: usize, state: u32| list_set_state(l.list, Some(i), state, SELECTED | FOCUSED);
    if !p.again {
        list_scroll_to(l.list, 0);
    } else if let Some(new) = &p.all {
        list_set_state(l.list, None, SELECTED, SELECTED | FOCUSED);
        new.iter().for_each(|&i| set(i, 0));
        // The file that had it, or else the one that took its place.
        if let Some(i) = p.focus.or(was.filter(|_| p.rows > 0).map(|i| i.min(p.rows - 1))) {
            list_set_state(l.list, Some(i), FOCUSED, FOCUSED);
        }
    } else {
        p.keep.iter().for_each(|&i| set(i, SELECTED));
        // Where the arrow keys go on from.
        if let Some(i) = p.focus {
            set(i, if p.keep.contains(&i) { SELECTED | FOCUSED } else { FOCUSED });
        } else if let Some(i) = was.filter(|_| p.rows > 0) {
            // The focused file is gone, so the one that took its place is next.
            set(i.min(p.rows - 1), FOCUSED);
        }
    }
    invalidate(l.list, None, false);
    show_status(l);
    if p.open && p.rows > 0 {
        post(l.main, M_MENU, 2, 0);
    }
}

/// Opens the first result, once it is a result of what is in the search box now.
pub fn open_when_ready(l: &Look) {
    let ready = data(|d| {
        d.enter = d.found.mine != l.s.stamp.load(Relaxed);
        !d.enter
    });
    if ready == Some(true) {
        open_selected(l, true);
    }
}

/// The full paths at some list positions, and whether each is a folder. Takes the lock once, however many there are.
pub fn paths_at(l: &Look, at: &[usize]) -> Vec<(String, bool)> {
    let read = |d: &mut Data| {
        let x = l.s.db();
        at.iter().filter_map(|&i| x.row(&d.found, i)).map(|(v, r)| (v.ix.path(r), v.ix.is_dir(r))).collect()
    };
    data(read).unwrap_or_default()
}

/// Reads one row into `d.row`. Gives back the kind of file whose icon and type have to be asked for first.
fn read_row(l: &Look, d: &mut Data, i: usize) -> Option<String> {
    if d.row.as_ref().is_some_and(|r| r.item == i) {
        return None;
    }
    d.row = Some(Row { item: i, ..Row::default() });
    let (path, dir, size, mtime, source, runs) = {
        let x = l.s.db();
        let (v, r) = x.row(&d.found, i)?;
        let path = v.ix.path(r);
        let runs = if d.settings.show_runs { x.runs.of(&path) } else { 0 };
        (path, v.ix.is_dir(r), v.ix.size[r], v.ix.mtime[r], v.source.clone(), runs)
    };
    let mut row = Row { item: i, ..Row::default() };
    if (d.settings.show_created || d.settings.show_accessed) && !elsewhere(&path, &source, 0) {
        if let Some(&(made, read)) = d.dates.get(&i) {
            row.text[5] = time_text(made);
            row.text[6] = time_text(read);
        } else {
            if d.dates.len() >= MAX_DATES {
                d.dates.clear();
            }
            // So that it is asked for once.
            d.dates.insert(i, (0, 0));
            let mut m = l.s.mail();
            if m.undated.len() >= MAX_DATES || m.undated.first().is_some_and(|u| u.screen != d.screen) {
                m.undated.clear();
            }
            m.undated.push(Undated { screen: d.screen, item: i, path: path.clone(), source });
            drop(m);
            l.s.wires.dates.set();
        }
    }
    let (folder, name) = split_path(&path);
    let key = if dir { "/".to_owned() } else { ext_of(name) };
    row.text[0] = shown(name);
    row.text[1] = shown(folder);
    if !dir {
        row.text[2] = size_text(size);
    }
    row.text[4] = time_text(mtime);
    if runs > 0 {
        row.text[7] = grouped(runs);
    }
    let Some((icon, kind)) = d.kinds.get(&key) else {
        d.row = None;
        return Some(key);
    };
    row.icon = Some(*icon);
    row.text[3].clone_from(kind);
    d.row = Some(row);
    None
}

/// Makes `d.row` hold a row. Asks Windows about a new kind of file with nothing borrowed, because that can bring other messages.
fn ready_row(l: &Look, i: usize) {
    if let Some(key) = data(|d| read_row(l, d, i)).flatten() {
        let kind = kind_of((key != "/").then_some(&key));
        data(|d| {
            keep_kind(&mut d.kinds, key, kind);
            read_row(l, d, i);
        });
    }
}

/// Looks at a row that `ready_row` has read.
fn with_row<T>(i: usize, f: impl FnOnce(&Data, &Row) -> Option<T>) -> Option<T> {
    data(|d| d.row.as_ref().filter(|r| r.item == i).and_then(|r| f(d, r))).flatten()
}

/// Takes the dates that were found.
fn show_dates(l: &Look) {
    let taken = data(|d| {
        let dated = std::mem::take(&mut l.s.mail().dated);
        for g in dated.into_iter().filter(|g| g.screen == d.screen) {
            if let Some(dates) = d.dates.get_mut(&g.item) {
                *dates = g.dates;
            }
        }
        d.forget_row();
    });
    if taken.is_some() {
        invalidate(l.list, None, false);
    } else {
        // Busy with something further out: take them once that is over.
        post(l.main, M_DATES, 0, 0);
    }
}

/// Fills in what the list asks for about one cell.
fn show_cell(l: &Look, item: usize, col: i32, text: Option<&mut [u16]>, icon: Option<&mut i32>) {
    if let Some(to) = text {
        ready_row(l, item);
        let col = usize::try_from(col).unwrap_or(usize::MAX);
        let text = with_row(item, |_, r| r.text.get(col).cloned()).unwrap_or_default();
        let room = to.len() - 1;
        let mut n = 0;
        for (to, u) in to[..room].iter_mut().zip(text.encode_utf16()) {
            *to = u;
            n += 1;
        }
        to[n] = 0;
    }
    if let Some(icon) = icon {
        // None: `draw_icon` draws it, since the list would not centre it in the row.
        *icon = NO_ICON;
    }
}

/// Draws a name with what was searched for in bold. False leaves it to the list: when nothing is bold, for a row that is selected or under
/// the mouse, which has another background, and for a name that needs dots at its end.
fn draw_name(l: &Look, dc: Dc, item: usize, hot: bool) -> bool {
    // The state in the message says that every row is selected, in a list that always shows its selection.
    if hot || list_is_selected(l.list, item) {
        return false;
    }
    ready_row(l, item);
    let parts = with_row(item, |d, r| d.editing.is_none().then(|| pieces(&r.text[0], &d.found.terms))).unwrap_or_default();
    let Some(r) = list_rect(l.list, item, LABEL_PART).filter(|_| !parts.is_empty()) else { return false };
    let p = &l.paint;
    let (mut x, mut high) = (r.l + l.px(2), 0);
    let mut texts = Vec::new();
    for (text, bold) in parts {
        let font = if bold { p.bold } else { p.font };
        let text: Vec<u16> = text.encode_utf16().collect();
        let (w, h) = dc.with_font(font, || dc.extent(&text));
        texts.push((x, text, font));
        x += w;
        high = h;
    }
    let fits = x <= r.r - l.px(2);
    if fits {
        dc.text_color(p.text);
        for (x, text, font) in texts {
            dc.with_font(font, || dc.write_at(x, r.t + (r.h() - high) / 2, &text));
        }
    }
    fits
}

/// Draws a row's icon in the space the list keeps for it, centred.
fn draw_icon(l: &Look, dc: Dc, item: usize) {
    ready_row(l, item);
    let Some(icon) = with_row(item, |_, r| r.icon) else { return };
    let Some(r) = list_rect(l.list, item, ICON_PART) else { return };
    let (w, h) = l.images.size();
    l.images.draw(icon, dc, r.l + (r.w() - w) / 2, r.t + (r.h() - h) / 2);
}

/// Answers the list.
fn notify(l: &Look, n: Notify) -> isize {
    match n {
        Notify::Cell { item, col, text, icon } => show_cell(l, item, col, text, icon),
        Notify::Draw { stage: BEFORE, .. } => return ASK_ITEMS,
        Notify::Draw { stage: BEFORE_ITEM, .. } => return ASK_ITEMS | ASK_AFTER,
        Notify::Draw { stage: AFTER_ITEM, dc, item, .. } => draw_icon(l, dc, item),
        Notify::Draw { stage: BEFORE_CELL, dc, item, col, hot, color } => {
            if col == 0 && l.highlight && draw_name(l, dc, item, hot) {
                return DRAWN;
            }
            *color = if col == 0 { l.paint.text } else { l.paint.dim };
            return NEW_COLOR;
        }
        Notify::Column(col) => {
            if let Some((sort, desc)) = clicked(col, l.sort, l.desc) {
                sort_by(sort, desc);
            }
        }
        Notify::Drag => post(l.main, M_DRAG, 0, 0),
        // Only F2 and the menu start it. A second click on a name is too easily made by accident.
        Notify::EditBegins => return (data(|d| d.editing.is_some()) != Some(true)).into(),
        Notify::EditEnds { text } => {
            let name = if text { text_of(list_edit_box(l.list)) } else { String::new() };
            // Done by the message loop: here the list is still at work. The message only wakes it.
            data(|d| {
                if let Some(path) = d.editing.take() {
                    d.renamed = Some((path, name));
                }
            });
            post(l.main, M_RENAME, 0, 0);
        }
        Notify::Open => post(l.main, M_MENU, 1, 0),
        Notify::Draw { .. } | Notify::Other => {}
    }
    0
}

/// Sorts the list by another column.
pub fn sort_by(sort: usize, desc: bool) {
    update(|l| (l.sort, l.desc) = (sort, desc));
    if let Some(l) = look() {
        invalidate(l.header, None, false);
    }
    ask();
}

/// Shows and focuses the window.
pub fn bring_up(l: &Look) {
    show(l.main, if is_minimized(l.main) { SW_RESTORE } else { SW_SHOW });
    to_front(l.main);
    focus(l.edit);
    select_text(l.edit, 0, -1);
}

fn set_visible(l: &Look, on: bool) {
    l.s.mail().visible = on;
    if on {
        // Catch up on what changed while nobody was looking.
        l.s.wake();
        l.s.wires.find.set();
    }
}

/// Notes the window's place and columns for next time.
fn remember(l: &Look) {
    let place = placement(l.main);
    let cols = std::array::from_fn(|i| list_width(l.list, i) * 96 / l.dpi);
    data(|d| {
        let s = &mut d.settings;
        if let Some((r, max)) = place {
            (s.x, s.y, s.w, s.h, s.max) = (r.l, r.t, r.w(), r.h(), max);
        }
        (s.cols, s.sort, s.desc) = (cols, l.sort, l.desc);
    });
}

/// Saves everything while Windows waits, at log-off or shutdown: it may end the process as soon as the message is answered. The settings
/// come first, as the indexes can be made again.
fn end_session(l: &Look) {
    remember(l);
    // If it fails, the old settings stay; there is nobody left to tell.
    if let Some(text) = data(|d| d.settings.text()) {
        let _ = crate::tasks::save_settings(&l.s.dir, &text);
    }
    crate::tasks::save_runs(l.s);
    l.s.quit_all();
    // At most about four seconds: Windows does not wait long for anyone.
    for _ in 0..200 {
        if l.s.mail().done >= 2 {
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// The list, or none while there is none.
pub fn list() -> Hwnd {
    look().map(|l| l.list).unwrap_or_default()
}

/// What the window answers. Nothing leaves the message to Windows.
pub fn answer(h: Hwnd, m: Message) -> Option<isize> {
    let l = &look()?;
    let p = &l.paint;
    match m {
        Message::Paint => paint(h, |dc| draw(l, dc)),
        Message::Erase => return Some(1),
        Message::Size { minimized } => {
            if !minimized {
                layout();
            }
            set_visible(l, !minimized);
        }
        Message::Shown(on) => {
            set_visible(l, on);
            return None;
        }
        Message::Focus => focus(l.edit),
        Message::Smallest(size) => *size = [l.px(460), l.px(300)],
        Message::Notify(n) => return Some(notify(l, n)),
        Message::DrawButton(b) => {
            draw_button(l, &b);
            return Some(1);
        }
        Message::Command { id, code, from } => command(l, id, code, from),
        Message::Colors { dc, edit: true, .. } => {
            dc.text_color(p.text);
            dc.back_color(p.field);
            return Some(brush_answer(p.b_field));
        }
        Message::Colors { dc, control, .. } => {
            dc.text_color(if control == l.left && status(l).1 { p.red } else { p.dim });
            dc.back_color(p.back);
            return Some(brush_answer(p.b_back));
        }
        Message::ContextMenu { control, at } => {
            if control == l.list {
                post(h, M_MENU, 0, at);
            }
        }
        Message::Restyle => dress(settings().theme),
        Message::Dpi { dpi, place: r } => {
            let dpi = dpi.max(48);
            for i in 0..HEADS.len() {
                list_set_width(l.list, i, list_width(l.list, i) * dpi / l.dpi);
            }
            update(|l| l.dpi = dpi);
            fonts();
            place(h, r.l, r.t, r.w(), r.h(), None);
            layout();
        }
        Message::Device => {
            l.s.mail().devices += 1;
            l.s.wake();
            return Some(1);
        }
        Message::Shortcut => {
            if in_front() == h && !is_minimized(h) {
                show(h, if l.tray { SW_HIDE } else { SW_MINIMIZE });
            } else {
                bring_up(l);
            }
        }
        Message::Close if l.tray => show(h, SW_HIDE),
        Message::Close => destroy(h),
        Message::Destroy => {
            remember(l);
            // An icon left behind would stay until the mouse passes over it.
            if l.tray {
                crate::menus::set_tray(false);
            }
            quit();
        }
        // Nothing here is a reason to stay.
        Message::MayEnd => return Some(1),
        Message::End(false) => return None,
        Message::End(true) => {
            end_session(l);
            // With nothing left running, closing is all there is to do if Windows leaves the process be.
            destroy(h);
        }
        Message::Own(M_FOUND, _) => show_found(l),
        Message::Own(M_STATUS, _) => show_status(l),
        Message::Own(M_DATES, _) => show_dates(l),
        Message::Own(M_TRAY, what) => match what & 0xFFFF {
            LEFT_UP => bring_up(l),
            RIGHT_UP => post(h, M_TRAY_MENU, 0, 0),
            _ => {}
        },
        Message::Own(M_SHOW, _) => bring_up(l),
        Message::Own(..) => return None,
    }
    Some(0)
}

fn command(l: &Look, id: usize, code: usize, from: Hwnd) {
    if id == ID_EDIT {
        // The list passes on what the box for a new name says, and that has the number of the search box.
        if from != l.edit {
            return;
        }
        if code == CHANGED {
            ask();
        } else if code == GOT_FOCUS || code == LOST_FOCUS {
            invalidate(l.main, Some(Rect { l: 0, t: 0, r: 32000, b: l.px(48) }), false);
        }
    } else if code != CLICKED {
    } else if id == ID_GEAR {
        post(l.main, M_GEAR, 0, 0);
    } else if let Some(k) = pill(id) {
        set_filter(k);
    }
}

pub fn set_filter(k: usize) {
    update(|l| l.filter = k);
    let Some(l) = look() else { return };
    for (i, &h) in l.pills.iter().enumerate() {
        set_text(h, &pill_name(i, i == k));
        invalidate(h, None, false);
    }
    ask();
}

/// The box a name is edited in, in the theme's colours.
pub fn name_box_colors(dc: Dc) -> Option<isize> {
    let p = look()?.paint;
    dc.text_color(p.text);
    dc.back_color(p.field);
    Some(brush_answer(p.b_field))
}

pub fn is_header(h: Hwnd) -> bool {
    look().is_some_and(|l| l.header == h)
}

/// Whether the user may change the width of a column.
pub fn may_resize(col: i32) -> bool {
    look().is_none_or(|l| usize::try_from(col).is_ok_and(|c| l.has_column(c)))
}

/// Draws the column headers, which have no dark theme of their own.
pub fn draw_heading(h: &Heading) -> Option<isize> {
    let l = look()?;
    let (p, r, dc) = (&l.paint, h.rect, h.dc);
    match h.stage {
        BEFORE => {
            dc.flat(client(l.header), p.panel);
            Some(ASK_ITEMS)
        }
        BEFORE_ITEM => {
            dc.flat(r, if h.hot { p.hover } else { p.panel });
            dc.flat(Rect { l: r.r - 1, t: r.t + l.px(5), r: r.r, b: r.b - l.px(5) }, p.border);
            if let Some(name) = HEADS.get(h.col) {
                let sorted = h.col == l.sort;
                let arrow = match (sorted, l.desc) {
                    (false, _) => "",
                    (_, true) => "  ↓",
                    _ => "  ↑",
                };
                let side = if is_number(h.col) { DT_RIGHT } else { 0 };
                let within = Rect { l: r.l + l.px(8), r: r.r - l.px(8), ..r };
                dc.write(p.font, if sorted { p.text } else { p.dim }, &format!("{name}{arrow}"), within, side | DT_END_ELLIPSIS);
            }
            Some(DRAWN)
        }
        _ => None,
    }
}

/// Whether a column has numbers, which stand on the right.
pub fn is_number(col: usize) -> bool {
    col == 2 || col == 7
}

/// Says something. `how` is the sign beside it.
pub fn tell(text: &str, how: u32) {
    let main = look().map(|l| l.main).unwrap_or_default();
    keep_focus(|| message_box(main, text, crate::text::NAME, how));
}

/// Asks something that is answered with yes or no.
pub fn agrees(text: &str, how: u32) -> bool {
    let main = look().map(|l| l.main).unwrap_or_default();
    keep_focus(|| message_box(main, text, crate::text::NAME, MB_YESNO | how)) == IDYES
}
