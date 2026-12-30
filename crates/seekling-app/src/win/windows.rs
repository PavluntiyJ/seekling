//! Windows, messages, menus and the keyboard.

use super::{Hwnd, Rect, instance, none};
use seekling_native::{until_zero, wide};
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::POINT;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::SystemServices::{SS_CENTERIMAGE, SS_ENDELLIPSIS, SS_NOPREFIX, SS_RIGHT};
use windows_sys::Win32::UI::Controls::*;
use windows_sys::Win32::UI::HiDpi::{GetDpiForSystem, GetDpiForWindow};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::Shell::SetWindowSubclass;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

pub use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    VK_CONTROL, VK_DELETE, VK_DOWN, VK_ESCAPE, VK_F1, VK_F2, VK_F3, VK_F5, VK_LBUTTON, VK_MENU, VK_NEXT, VK_RETURN, VK_SHIFT, VK_TAB, VK_UP,
};
pub use windows_sys::Win32::UI::WindowsAndMessaging::{
    IDYES, MB_DEFBUTTON2, MB_ICONERROR, MB_ICONINFORMATION, MB_ICONQUESTION, MB_ICONWARNING, MB_OK, MB_YESNO, SW_HIDE, SW_MAXIMIZE,
    SW_MINIMIZE, SW_RESTORE, SW_SHOW, SW_SHOWMINNOACTIVE, WM_CHAR, WM_KEYDOWN, WM_KEYFIRST, WM_KEYLAST, WM_SYSKEYDOWN,
};

/// The icon in the program's resources.
const ICON: *const u16 = std::ptr::without_provenance(1);

/// Sends a message.
///
/// # Safety
/// `w` and `l` must be what the message asks for.
pub(super) unsafe fn send(h: Hwnd, m: u32, w: usize, l: isize) -> isize {
    // SAFETY: as above.
    unsafe { SendMessageW(h.raw(), m, w, l) }
}

/// Puts a message in the queue. Windows takes none there that would point somewhere.
pub fn post(h: Hwnd, m: u32, w: usize, l: isize) {
    if !h.is_none() {
        // SAFETY: takes plain values.
        unsafe { PostMessageW(h.raw(), m, w, l) };
    }
}

/// Lets a program that is in the background come to the front.
pub fn allow_foreground() {
    // SAFETY: takes a number.
    unsafe { AllowSetForegroundWindow(ASFW_ANY) };
}

/// Makes the controls of the window known to Windows.
pub fn init_controls() {
    let all = INITCOMMONCONTROLSEX { dwSize: size_of::<INITCOMMONCONTROLSEX>() as u32, dwICC: 0xFF };
    // SAFETY: the record has its size in it.
    unsafe { InitCommonControlsEx(&all) };
}

/// The icon of the program, in this size.
pub(super) fn own_icon(size: i32) -> HICON {
    // SAFETY: the name is a number.
    unsafe { LoadImageW(instance(), ICON, IMAGE_ICON, size, size, LR_SHARED) }
}

/// Creates the window, hidden, and its class. `place` is where it was the last time.
pub fn create_main(class: &str, title: &str, dpi: i32, place: Option<Rect>, size: (i32, i32)) -> Hwnd {
    let (class, title) = (wide(class), wide(title));
    // SAFETY: every text ends in a zero and is there until the calls are over; the class name is copied.
    unsafe {
        let c = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(super::procs::window_proc),
            hInstance: instance(),
            hIcon: LoadImageW(instance(), ICON, IMAGE_ICON, 0, 0, LR_SHARED | LR_DEFAULTSIZE),
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            lpszClassName: class.as_ptr(),
            hIconSm: own_icon(dpi / 6),
            ..Default::default()
        };
        RegisterClassExW(&c);
        let start = (CW_USEDEFAULT, CW_USEDEFAULT, size.0, size.1);
        // A remembered place may be on a screen that is gone.
        let known = place.filter(|r| r.w() > 0 && !MonitorFromRect(&r.raw(), MONITOR_DEFAULTTONULL).is_null());
        let (x, y, w, h) = known.map_or(start, |r| (r.l, r.t, r.w(), r.h()));
        let style = WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN;
        Hwnd::new(CreateWindowExW(0, class.as_ptr(), title.as_ptr(), style, x, y, w, h, none(), none(), instance(), null()))
    }
}

#[derive(Clone, Copy)]
pub enum Control {
    /// A text that is never shown. One right before a control is the name screen readers give it.
    Label,
    Edit,
    Button,
    List,
    /// An end of the status bar.
    Left,
    Right,
}

pub fn create_control(parent: Hwnd, kind: Control, id: usize, text: &str) -> Hwnd {
    let there = WS_CHILD | WS_VISIBLE;
    // No prefix, centred, cut off with dots.
    let status = there | SS_NOPREFIX | SS_CENTERIMAGE | SS_ENDELLIPSIS;
    let (class, style) = match kind {
        Control::Label => ("STATIC", WS_CHILD),
        Control::Edit => ("EDIT", there | WS_TABSTOP | ES_AUTOHSCROLL as u32),
        Control::Button => ("BUTTON", there | WS_TABSTOP | BS_OWNERDRAW as u32),
        Control::List => {
            ("SysListView32", there | WS_TABSTOP | LVS_REPORT | LVS_OWNERDATA | LVS_SHOWSELALWAYS | LVS_SHAREIMAGELISTS | LVS_EDITLABELS)
        }
        Control::Left => ("STATIC", status),
        Control::Right => ("STATIC", status | SS_RIGHT),
    };
    let (class, text) = (wide(class), wide(text));
    let size = if matches!(kind, Control::Label) { 0 } else { 10 };
    let id = std::ptr::without_provenance_mut(id);
    // SAFETY: both texts end in a zero.
    Hwnd::new(unsafe { CreateWindowExW(0, class.as_ptr(), text.as_ptr(), style, 0, 0, size, size, parent.raw(), id, instance(), null()) })
}

/// Sees the messages of the list before the list does.
pub fn watch_list(list: Hwnd) {
    // SAFETY: the procedure is there as long as the program.
    unsafe { SetWindowSubclass(list.raw(), Some(super::procs::list_proc), 1, 0) };
}

/// The window of another instance.
pub fn find_window(class: &str) -> Option<Hwnd> {
    // SAFETY: the text ends in a zero.
    let h = Hwnd::new(unsafe { FindWindowW(wide(class).as_ptr(), null()) });
    (!h.is_none()).then_some(h)
}

pub fn destroy(h: Hwnd) {
    // SAFETY: takes a window.
    unsafe { DestroyWindow(h.raw()) };
}
pub fn is_window(h: Hwnd) -> bool {
    // SAFETY: takes a window.
    unsafe { IsWindow(h.raw()) != 0 }
}
pub fn show(h: Hwnd, how: SHOW_WINDOW_CMD) {
    // SAFETY: takes a window.
    unsafe { ShowWindow(h.raw(), how) };
}
pub fn is_visible(h: Hwnd) -> bool {
    // SAFETY: takes a window.
    unsafe { IsWindowVisible(h.raw()) != 0 }
}
pub fn is_minimized(h: Hwnd) -> bool {
    // SAFETY: takes a window.
    unsafe { IsIconic(h.raw()) != 0 }
}
pub fn to_front(h: Hwnd) {
    // SAFETY: takes a window.
    unsafe { SetForegroundWindow(h.raw()) };
}
pub fn in_front() -> Hwnd {
    // SAFETY: takes nothing.
    Hwnd::new(unsafe { GetForegroundWindow() })
}
pub fn focus(h: Hwnd) {
    // SAFETY: takes a window.
    unsafe { SetFocus(h.raw()) };
}
pub fn focused() -> Hwnd {
    // SAFETY: takes nothing.
    Hwnd::new(unsafe { GetFocus() })
}
pub fn quit() {
    // SAFETY: takes a number.
    unsafe { PostQuitMessage(0) };
}

/// Moves a window without bringing it forward, and shows or hides it if `show` says so.
pub fn place(h: Hwnd, x: i32, y: i32, w: i32, hh: i32, show: Option<bool>) {
    let how = match show {
        Some(true) => SWP_SHOWWINDOW,
        Some(false) => SWP_HIDEWINDOW,
        None => 0,
    };
    // SAFETY: takes a window and numbers.
    unsafe { SetWindowPos(h.raw(), none(), x, y, w, hh, SWP_NOZORDER | SWP_NOACTIVATE | how) };
}

/// The inside of a window. Its left upper corner is zero.
pub fn client(h: Hwnd) -> Rect {
    let mut r = Rect::default().raw();
    // SAFETY: the record is whole.
    unsafe { GetClientRect(h.raw(), &mut r) };
    r.into()
}

/// Where a window is when it is neither minimized nor maximized, and whether it is maximized now.
pub fn placement(h: Hwnd) -> Option<(Rect, bool)> {
    let mut p = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
    // SAFETY: the record has its size in it.
    let ok = unsafe { GetWindowPlacement(h.raw(), &mut p) } != 0;
    ok.then(|| (p.rcNormalPosition.into(), p.showCmd == SW_SHOWMAXIMIZED as u32))
}

pub fn set_text(h: Hwnd, text: &str) {
    // SAFETY: the text ends in a zero.
    unsafe { SetWindowTextW(h.raw(), wide(text).as_ptr()) };
}

/// The text of a box, up to 1023 units.
pub fn text_of(h: Hwnd) -> String {
    let mut b = [0; 1024];
    // SAFETY: the buffer is as long as it is said to be.
    unsafe { GetWindowTextW(h.raw(), b.as_mut_ptr(), b.len() as i32) };
    until_zero(&b)
}

/// Has a window drawn again: all of it, or the part in `r`.
pub fn invalidate(h: Hwnd, r: Option<Rect>, erase: bool) {
    let r = r.map(Rect::raw);
    // SAFETY: the record is there until the call is over.
    unsafe { InvalidateRect(h.raw(), r.as_ref().map_or(null(), |r| r), erase.into()) };
}

pub fn dpi_of(h: Hwnd) -> i32 {
    // SAFETY: takes a window.
    unsafe { GetDpiForWindow(h.raw()) }.cast_signed()
}
pub fn system_dpi() -> i32 {
    // SAFETY: takes nothing.
    unsafe { GetDpiForSystem() }.cast_signed()
}

/// Whether a key was held when the message at hand was sent.
pub fn held(key: VIRTUAL_KEY) -> bool {
    // SAFETY: takes a number.
    unsafe { GetKeyState(key.into()) < 0 }
}

/// Registers the global shortcut in place of the old one, or only removes that.
pub fn set_shortcut(h: Hwnd, key: Option<(u32, u32)>) -> bool {
    // SAFETY: both take a window and numbers.
    unsafe {
        UnregisterHotKey(h.raw(), 1);
        key.is_none_or(|(mods, key)| RegisterHotKey(h.raw(), 1, mods | MOD_NOREPEAT, key) != 0)
    }
}

/// Where the mouse is.
pub fn mouse() -> (i32, i32) {
    let mut p = POINT::default();
    // SAFETY: the record is whole.
    unsafe { GetCursorPos(&mut p) };
    (p.x, p.y)
}
/// A point in a window as one on the screen.
pub fn on_screen(h: Hwnd, x: i32, y: i32) -> (i32, i32) {
    let mut p = POINT { x, y };
    // SAFETY: the record is whole.
    unsafe { ClientToScreen(h.raw(), &mut p) };
    (p.x, p.y)
}

pub fn message_box(h: Hwnd, text: &str, title: &str, how: MESSAGEBOX_STYLE) -> MESSAGEBOX_RESULT {
    // SAFETY: both texts end in a zero.
    unsafe { MessageBoxW(h.raw(), wide(text).as_ptr(), wide(title).as_ptr(), how) }
}

// The search box.

/// The most a box takes, in UTF-16 units.
pub fn limit_text(edit: Hwnd, units: usize) {
    // SAFETY: takes numbers.
    unsafe { send(edit, EM_LIMITTEXT, units, 0) };
}
/// What an empty box says.
pub fn set_hint(edit: Hwnd, text: &str) {
    // SAFETY: the text ends in a zero, and is copied.
    unsafe { send(edit, EM_SETCUEBANNER, 1, wide(text).as_ptr() as isize) };
}
/// Selects from one unit to another; -1 is the end.
pub fn select_text(edit: Hwnd, from: usize, to: isize) {
    // SAFETY: takes numbers.
    unsafe { send(edit, EM_SETSEL, from, to) };
}
/// Puts the cursor behind the text.
pub fn cursor_to_end(edit: Hwnd) {
    select_text(edit, 100_000, 100_000);
}
/// Presses a button.
pub fn press(button: Hwnd) {
    post(button, BM_CLICK, 0, 0);
}

/// A message out of the queue.
pub struct Msg(MSG);

impl Msg {
    /// Waits for the next one. Nothing once the program is to end.
    pub fn next() -> Option<Msg> {
        let mut m = MSG::default();
        // SAFETY: the record is whole.
        (unsafe { GetMessageW(&mut m, none(), 0, 0) } > 0).then_some(Msg(m))
    }
    pub fn window(&self) -> Hwnd {
        Hwnd::new(self.0.hwnd)
    }
    pub fn kind(&self) -> u32 {
        self.0.message
    }
    pub fn w(&self) -> usize {
        self.0.wParam
    }
    pub fn l(&self) -> isize {
        self.0.lParam
    }
    /// Hands it to its window.
    pub fn dispatch(&self) {
        // SAFETY: it is as `GetMessageW` gave it.
        unsafe {
            TranslateMessage(&self.0);
            DispatchMessageW(&self.0);
        }
    }
    /// Lets the keys that go from control to control do that in window `h`.
    pub fn moves_focus(&self, h: Hwnd) -> bool {
        // SAFETY: it is as `GetMessageW` gave it.
        unsafe { IsDialogMessageW(h.raw(), &self.0) != 0 }
    }
}

/// A menu that goes when it is dropped, unless it has become part of another.
pub struct Menu(HMENU);

impl Menu {
    pub fn new() -> Menu {
        // SAFETY: takes nothing.
        Menu(unsafe { CreatePopupMenu() })
    }
    fn add(&self, flags: MENU_ITEM_FLAGS, id: usize, text: &str) {
        // SAFETY: the text ends in a zero, and is copied. An `id` that is a menu comes from `sub`.
        unsafe { AppendMenuW(self.0, flags, id, wide(text).as_ptr()) };
    }
    pub fn item(&self, id: usize, text: &str, checked: bool) {
        self.add(if checked { MF_CHECKED } else { MF_STRING }, id, text);
    }
    /// An entry that nobody can choose.
    pub fn grey(&self, text: &str) {
        self.add(MF_GRAYED, 0, text);
    }
    pub fn line(&self) {
        self.add(MF_SEPARATOR, 0, "");
    }
    pub fn sub(&self, child: Menu, text: &str) {
        self.add(MF_POPUP, child.0 as usize, text);
        std::mem::forget(child);
    }
    /// Shows an entry as the one that a double click takes.
    pub fn set_default(&self, id: u32) {
        // SAFETY: takes a menu and numbers.
        unsafe { SetMenuDefaultItem(self.0, id, 0) };
    }
    pub(super) fn raw(&self) -> HMENU {
        self.0
    }
    /// Shows the menu and returns what was chosen, or 0. `right` lets it end at the point instead of beginning there.
    pub fn choose(self, h: Hwnd, at: (i32, i32), right: bool) -> usize {
        let how = TPM_RETURNCMD | if right { TPM_RIGHTALIGN } else { 0 };
        // SAFETY: takes a menu, a window and numbers.
        unsafe { TrackPopupMenu(self.0, how, at.0, at.1, 0, h.raw(), null()) }.max(0) as usize
    }
}

impl Drop for Menu {
    fn drop(&mut self) {
        // SAFETY: the menu is ours, and in no other one.
        unsafe { DestroyMenu(self.0) };
    }
}
