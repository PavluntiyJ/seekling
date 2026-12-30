//! The list and its header.

use super::windows::send;
use super::{Hwnd, Images, Obj, Rect};
use seekling_native::wide;
use windows_sys::Win32::Foundation::RECT;
use windows_sys::Win32::UI::Controls::*;

/// Whether a row has the focus, and whether it is selected.
pub const FOCUSED: u32 = LVIS_FOCUSED;
pub const SELECTED: u32 = LVIS_SELECTED;

/// The parts of a row that `list_rect` knows.
pub const ICON_PART: u32 = LVIR_ICON;
pub const LABEL_PART: u32 = LVIR_LABEL;

/// Sends a list a message that takes only numbers.
fn numbers(h: Hwnd, m: u32, w: usize, l: isize) -> isize {
    // SAFETY: that is said of every message in this file that comes through here.
    unsafe { send(h, m, w, l) }
}

/// Whole rows are selected, columns can be moved, tips show names that are cut off, and nothing flickers.
pub fn list_setup(h: Hwnd) {
    let how = LVS_EX_FULLROWSELECT | LVS_EX_HEADERDRAGDROP | LVS_EX_LABELTIP | LVS_EX_DOUBLEBUFFER;
    numbers(h, LVM_SETEXTENDEDLISTVIEWSTYLE, how as usize, how as isize);
}
pub fn list_header(h: Hwnd) -> Hwnd {
    Hwnd(numbers(h, LVM_GETHEADER, 0, 0))
}
pub fn list_add_column(h: Hwnd, i: usize, title: &str, width: i32, right: bool) {
    let mut title = wide(title);
    let c = LVCOLUMNW {
        mask: LVCF_FMT | LVCF_WIDTH | LVCF_TEXT,
        fmt: if right { LVCFMT_RIGHT } else { LVCFMT_LEFT },
        cx: width,
        pszText: title.as_mut_ptr(),
        ..Default::default()
    };
    // SAFETY: the record and the text are there until the call is over.
    unsafe { send(h, LVM_INSERTCOLUMNW, i, (&raw const c) as isize) };
}
/// The icons of the rows, which the list shares with others.
pub fn list_set_icons(h: Hwnd, images: Images) {
    numbers(h, LVM_SETIMAGELIST, LVSIL_SMALL as usize, images.0);
}
/// Makes rows this high. An empty image list for the states of rows is what makes them higher than their icons.
pub fn list_set_height(h: Hwnd, height: i32) {
    let was = Images(numbers(h, LVM_SETIMAGELIST, LVSIL_STATE as usize, Images::new(1, height).0));
    if was != Images::default() {
        was.delete();
    }
}
pub fn list_set_colors(h: Hwnd, back: u32, text: u32) {
    for (m, color) in [(LVM_SETBKCOLOR, back), (LVM_SETTEXTBKCOLOR, back), (LVM_SETTEXTCOLOR, text)] {
        numbers(h, m, 0, color as isize);
    }
}

/// The next row after `after` in this state, or the first at all.
pub fn list_next(h: Hwnd, after: Option<usize>, state: u32) -> Option<usize> {
    usize::try_from(numbers(h, LVM_GETNEXTITEM, after.unwrap_or(usize::MAX), state as isize)).ok()
}
/// Selected rows, at most `most` of them.
pub fn list_selected(h: Hwnd, most: usize) -> Vec<usize> {
    let next = |at: &usize| list_next(h, Some(*at), LVNI_SELECTED);
    std::iter::successors(list_next(h, None, LVNI_SELECTED), next).take(most).collect()
}
pub fn list_selected_count(h: Hwnd) -> usize {
    numbers(h, LVM_GETSELECTEDCOUNT, 0, 0).max(0) as usize
}
pub fn list_is_selected(h: Hwnd, i: usize) -> bool {
    numbers(h, LVM_GETITEMSTATE, i, LVIS_SELECTED as isize) != 0
}
/// Sets the state in `mask` of one row, or of all.
pub fn list_set_state(h: Hwnd, i: Option<usize>, state: u32, mask: u32) {
    let v = LVITEMW { state, stateMask: mask, ..Default::default() };
    // SAFETY: the record is there until the call is over.
    unsafe { send(h, LVM_SETITEMSTATE, i.unwrap_or(usize::MAX), (&raw const v) as isize) };
}
pub fn list_scroll_to(h: Hwnd, i: usize) {
    numbers(h, LVM_ENSUREVISIBLE, i, 0);
}
/// Says how many rows there are. A refresh leaves the list where it is.
pub fn list_set_count(h: Hwnd, n: usize, refresh: bool) {
    let how = if refresh { LVSICF_NOINVALIDATEALL | LVSICF_NOSCROLL } else { 0 };
    // The control takes at most 100 million rows.
    numbers(h, LVM_SETITEMCOUNT, n.min(100_000_000), how as isize);
}
/// Where a part of a row is.
pub fn list_rect(h: Hwnd, i: usize, part: u32) -> Option<Rect> {
    let mut r = RECT { left: part.cast_signed(), ..Default::default() };
    // SAFETY: the record is whole, and there until the call is over.
    (unsafe { send(h, LVM_GETITEMRECT, i, (&raw mut r) as isize) } != 0).then(|| r.into())
}
pub fn list_width(h: Hwnd, col: usize) -> i32 {
    numbers(h, LVM_GETCOLUMNWIDTH, col, 0) as i32
}
pub fn list_set_width(h: Hwnd, col: usize, width: i32) {
    numbers(h, LVM_SETCOLUMNWIDTH, col, width as isize);
}
/// Lets the user edit the name of a row. The box for it, or nothing.
pub fn list_edit(h: Hwnd, i: usize) -> Option<Hwnd> {
    let b = Hwnd(numbers(h, LVM_EDITLABELW, i, 0));
    (!b.is_none()).then_some(b)
}
/// The box a name is edited in, if there is one.
pub fn list_edit_box(h: Hwnd) -> Hwnd {
    Hwnd(numbers(h, LVM_GETEDITCONTROL, 0, 0))
}

/// A brush as the answer to a message that asks for one.
pub fn brush_answer(b: Obj) -> isize {
    b.0
}
