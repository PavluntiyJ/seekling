//! What Windows calls: the procedure of the window, and the one that sees the messages of the list first. Here a message becomes a value
//! that is safe to look into.

use super::{Dc, Hwnd, Rect};
use crate::ui;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::HDC;
use windows_sys::Win32::System::Threading::{GetCurrentProcess, TerminateProcess};
use windows_sys::Win32::UI::Controls::*;
use windows_sys::Win32::UI::Shell::DefSubclassProc;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

/// A message to the window. What is borrowed is Windows' and is read again once the message is answered.
pub enum Message<'a> {
    Paint,
    /// The background is to be cleared.
    Erase,
    Size {
        minimized: bool,
    },
    Shown(bool),
    Focus,
    /// How small the window may become.
    Smallest(&'a mut [i32; 2]),
    Notify(Notify<'a>),
    DrawButton(Button),
    Command {
        id: usize,
        code: usize,
        from: Hwnd,
    },
    /// The colours of a text, or of the search box if `edit`.
    Colors {
        dc: Dc,
        control: Hwnd,
        edit: bool,
    },
    ContextMenu {
        control: Hwnd,
        at: isize,
    },
    /// Colours or themes of Windows have changed.
    Restyle,
    Dpi {
        dpi: i32,
        place: Rect,
    },
    /// A device came or went.
    Device,
    Shortcut,
    Close,
    Destroy,
    /// Windows asks whether the session may end, and then says whether it does.
    MayEnd,
    End(bool),
    /// One of the program's own.
    Own(u32, isize),
}

/// What the list says.
pub enum Notify<'a> {
    /// It asks for the text and the icon of a cell.
    Cell {
        item: usize,
        col: i32,
        text: Option<&'a mut [u16]>,
        icon: Option<&'a mut i32>,
    },
    Draw {
        stage: u32,
        dc: Dc,
        item: usize,
        col: i32,
        hot: bool,
        color: &'a mut u32,
    },
    Column(i32),
    Drag,
    /// A name is about to be edited, and has been. Without a text that was cancelled.
    EditBegins,
    EditEnds {
        text: bool,
    },
    /// A row was double-clicked.
    Open,
    Other,
}

/// A button to draw.
pub struct Button {
    pub id: usize,
    pub dc: Dc,
    pub rect: Rect,
    pub down: bool,
    pub focus: bool,
}

/// A part of the list's header to draw.
pub struct Heading {
    pub stage: u32,
    pub dc: Dc,
    pub rect: Rect,
    pub col: usize,
    pub hot: bool,
}

/// The stages and answers of drawing.
pub const BEFORE: u32 = CDDS_PREPAINT;
pub const BEFORE_ITEM: u32 = CDDS_ITEMPREPAINT;
pub const AFTER_ITEM: u32 = CDDS_ITEMPOSTPAINT;
pub const BEFORE_CELL: u32 = CDDS_ITEMPREPAINT | CDDS_SUBITEM;
pub const ASK_ITEMS: isize = CDRF_NOTIFYITEMDRAW as isize;
pub const ASK_AFTER: isize = CDRF_NOTIFYPOSTPAINT as isize;
pub const NEW_COLOR: isize = CDRF_NEWFONT as isize;
pub const DRAWN: isize = CDRF_SKIPDEFAULT as isize;

/// The icon of a row that has none.
pub const NO_ICON: i32 = I_IMAGENONE;

/// What the icon in the notification area reports: a button that went up.
pub const LEFT_UP: isize = WM_LBUTTONUP as isize;
pub const RIGHT_UP: isize = WM_RBUTTONUP as isize;

/// The codes of `Message::Command`.
pub const CLICKED: usize = BN_CLICKED as usize;
pub const CHANGED: usize = EN_CHANGE as usize;
pub const GOT_FOCUS: usize = EN_SETFOCUS as usize;
pub const LOST_FOCUS: usize = EN_KILLFOCUS as usize;

/// Ends the program when a panic passes by. A thread that is gone would leave a window that does nothing, and a panic must not go on into
/// Windows' own code.
pub struct EndOnPanic;

impl Drop for EndOnPanic {
    fn drop(&mut self) {
        if std::thread::panicking() {
            // At once. The usual way out runs code of DLLs, and that can wait for a lock which another thread holds.
            // SAFETY: takes the handle that stands for this process, and a number.
            unsafe { TerminateProcess(GetCurrentProcess(), 101) };
        }
    }
}

/// # Safety
/// The message must have come from Windows. `list` is the list, or none while there is none.
pub(super) unsafe fn decode<'a>(list: Hwnd, m: u32, w: WPARAM, l: LPARAM) -> Option<Message<'a>> {
    let (low, high) = (w & 0xFFFF, w >> 16 & 0xFFFF);
    // Any program can send a message that points nowhere.
    let there = l != 0;
    // SAFETY: the kind of message says what `l` points to, and that is there until the message is answered.
    Some(unsafe {
        match m {
            WM_PAINT => Message::Paint,
            WM_ERASEBKGND => Message::Erase,
            WM_SIZE => Message::Size { minimized: w == SIZE_MINIMIZED as usize },
            WM_SHOWWINDOW => Message::Shown(w != 0),
            WM_SETFOCUS => Message::Focus,
            WM_GETMINMAXINFO if there => {
                let info = l as *mut MINMAXINFO;
                Message::Smallest(&mut *(&raw mut (*info).ptMinTrackSize).cast())
            }
            WM_NOTIFY if there => Message::Notify(if list.is_none() { Notify::Other } else { notify(list, l) }),
            WM_DRAWITEM if there => {
                let d = &*(l as *const DRAWITEMSTRUCT);
                let state = d.itemState;
                let focus = state & ODS_FOCUS != 0 && state & ODS_NOFOCUSRECT == 0;
                Message::DrawButton(Button {
                    id: d.CtlID as usize,
                    dc: Dc(d.hDC),
                    rect: d.rcItem.into(),
                    down: state & ODS_SELECTED != 0,
                    focus,
                })
            }
            WM_COMMAND => Message::Command { id: low, code: high, from: Hwnd(l) },
            WM_CTLCOLORSTATIC | WM_CTLCOLOREDIT => Message::Colors { dc: Dc(w as HDC), control: Hwnd(l), edit: m == WM_CTLCOLOREDIT },
            WM_CONTEXTMENU => Message::ContextMenu { control: Hwnd(w as isize), at: l },
            WM_SETTINGCHANGE | WM_THEMECHANGED | WM_DWMCOLORIZATIONCOLORCHANGED => Message::Restyle,
            WM_DPICHANGED if there => Message::Dpi { dpi: low as i32, place: (*(l as *const RECT)).into() },
            WM_DEVICECHANGE => Message::Device,
            WM_HOTKEY => Message::Shortcut,
            WM_CLOSE => Message::Close,
            WM_DESTROY => Message::Destroy,
            WM_QUERYENDSESSION => Message::MayEnd,
            WM_ENDSESSION => Message::End(w != 0),
            WM_APP.. => Message::Own(m, l),
            _ => return None,
        }
    })
}

/// # Safety
/// `l` must be that of a WM_NOTIFY.
unsafe fn notify<'a>(list: Hwnd, l: LPARAM) -> Notify<'a> {
    // SAFETY: every one starts with this record, and for the list its code says what comes after it.
    unsafe {
        let head = &*(l as *const NMHDR);
        if Hwnd::new(head.hwndFrom) != list {
            return Notify::Other;
        }
        match head.code {
            LVN_GETDISPINFOW => {
                let v = &mut (*(l as *mut NMLVDISPINFOW)).item;
                let room = v.cchTextMax.max(0) as usize;
                let text =
                    (v.mask & LVIF_TEXT != 0 && !v.pszText.is_null() && room > 1).then(|| std::slice::from_raw_parts_mut(v.pszText, room));
                let icon = (v.mask & LVIF_IMAGE != 0).then_some(&mut v.iImage);
                Notify::Cell { item: v.iItem.max(0) as usize, col: v.iSubItem, text, icon }
            }
            NM_CUSTOMDRAW => {
                let d = &mut *(l as *mut NMLVCUSTOMDRAW);
                Notify::Draw {
                    stage: d.nmcd.dwDrawStage,
                    dc: Dc(d.nmcd.hdc),
                    item: d.nmcd.dwItemSpec,
                    col: d.iSubItem,
                    hot: d.nmcd.uItemState & CDIS_HOT != 0,
                    color: &mut d.clrText,
                }
            }
            LVN_COLUMNCLICK => Notify::Column((*(l as *const NMLISTVIEW)).iSubItem),
            LVN_BEGINDRAG => Notify::Drag,
            LVN_BEGINLABELEDITW => Notify::EditBegins,
            LVN_ENDLABELEDITW => Notify::EditEnds { text: !(*(l as *const NMLVDISPINFOW)).item.pszText.is_null() },
            LVN_ITEMACTIVATE => Notify::Open,
            _ => Notify::Other,
        }
    }
}

pub(super) unsafe extern "system" fn window_proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let _end = EndOnPanic;
    // SAFETY: Windows calls this with a message.
    let answer = unsafe { decode(ui::list(), m, w, l) }.and_then(|m| ui::answer(Hwnd::new(h), m));
    // SAFETY: hands on what came in.
    answer.unwrap_or_else(|| unsafe { DefWindowProcW(h, m, w, l) })
}

pub(super) unsafe extern "system" fn list_proc(h: HWND, m: u32, w: WPARAM, l: LPARAM, _id: usize, _main: usize) -> LRESULT {
    let _end = EndOnPanic;
    // SAFETY: as above; a WM_NOTIFY points to a record that says who sent it, and for the header its code says what comes after it.
    let answer = unsafe {
        match m {
            WM_CTLCOLOREDIT => ui::name_box_colors(Dc(w as HDC)),
            WM_NOTIFY if l != 0 => {
                let head = &*(l as *const NMHDR);
                match head.code {
                    _ if !ui::is_header(Hwnd::new(head.hwndFrom)) => None,
                    HDN_BEGINTRACKW | HDN_DIVIDERDBLCLICKW => {
                        // Nobody can pull a column open that isn't there: neither by dragging its edge nor by a double click on it.
                        (!ui::may_resize((*(l as *const NMHEADERW)).iItem)).then_some(1)
                    }
                    NM_CUSTOMDRAW => {
                        let d = &*(l as *const NMCUSTOMDRAW);
                        let hot = d.uItemState & (CDIS_HOT | CDIS_SELECTED) != 0;
                        ui::draw_heading(&Heading { stage: d.dwDrawStage, dc: Dc(d.hdc), rect: d.rc.into(), col: d.dwItemSpec, hot })
                    }
                    _ => None,
                }
            }
            _ => None,
        }
    };
    // SAFETY: hands on what came in.
    answer.unwrap_or_else(|| unsafe { DefSubclassProc(h, m, w, l) })
}

/// Whether the window looks into a message that has nothing in it.
#[cfg(test)]
pub fn is_ours(m: u32) -> bool {
    // SAFETY: with zeros there is nothing to point to.
    unsafe { decode(Hwnd::default(), m, 0, 0) }.is_some()
}
