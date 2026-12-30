//! Starting files, icons, the notification area, the clipboard and renaming.

use super::windows::own_icon;
use super::{Hwnd, Images};
use seekling_native::{until_zero, wide, wide_path};
use std::ffi::c_void;
use std::io::{Error, Result};
use std::ptr::null_mut;
use windows_sys::Win32::Foundation::GlobalFree;
use windows_sys::Win32::Storage::FileSystem::{FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_NORMAL, MoveFileExW};
use windows_sys::Win32::System::DataExchange::{CloseClipboard, EmptyClipboard, OpenClipboard, RegisterClipboardFormatW, SetClipboardData};
use windows_sys::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock};
use windows_sys::Win32::System::Ole::{CF_HDROP, CF_UNICODETEXT};
use windows_sys::Win32::UI::Shell::*;
use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

/// Runs a shell verb on a file; without one, what a double click does. `invoke` sends it through the file's own menu, as Properties needs.
pub fn execute(h: Hwnd, verb: Option<&str>, file: &str, folder: Option<&str>, invoke: bool) -> bool {
    let verb = verb.map(wide);
    let folder = folder.map(wide);
    let file = wide(file);
    let at = |text: &Option<Vec<u16>>| text.as_ref().map_or(std::ptr::null(), |t| t.as_ptr());
    let mut about = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOASYNC | if invoke { SEE_MASK_INVOKEIDLIST } else { 0 },
        hwnd: h.raw(),
        lpVerb: at(&verb),
        lpFile: file.as_ptr(),
        lpDirectory: at(&folder),
        nShow: SW_SHOWNORMAL,
        ..Default::default()
    };
    // SAFETY: the record has its size in it, and every text ends in a zero and is there until the call is over.
    unsafe { ShellExecuteExW(&mut about) != 0 }
}

/// Asks by a made-up name only, so no file is ever opened for it.
fn file_info(name: &str, dir: bool, what: SHGFI_FLAGS) -> (SHFILEINFOW, usize) {
    let mut out = SHFILEINFOW::default();
    let attrs = if dir { FILE_ATTRIBUTE_DIRECTORY } else { FILE_ATTRIBUTE_NORMAL };
    let how = what | SHGFI_SYSICONINDEX | SHGFI_SMALLICON | SHGFI_USEFILEATTRIBUTES;
    // SAFETY: the record is as long as the call is told.
    let got = unsafe { SHGetFileInfoW(wide(name).as_ptr(), attrs, &mut out, size_of::<SHFILEINFOW>() as u32, how) };
    (out, got)
}

/// Explorer's small icons, which are shared by all programs.
pub fn system_icons() -> Images {
    Images(file_info("folder", true, 0).1 as isize)
}

/// The number of the icon and the type name for an extension, or for folders if there is none.
pub fn kind_of(ext: Option<&str>) -> (i32, String) {
    let name = ext.map_or("folder".to_owned(), |e| format!("x.{e}"));
    let info = file_info(&name, ext.is_none(), SHGFI_TYPENAME).0;
    // The record is a packed one on some systems, so the text is copied out of it.
    let kind = info.szTypeName;
    (info.iIcon, until_zero(&kind))
}

/// Adds or removes the icon in the notification area. Clicks on it come back as `message`.
pub fn set_tray_icon(h: Hwnd, on: bool, size: i32, tip: &str, message: u32) {
    let mut about = NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: h.raw(),
        uID: 1,
        uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
        uCallbackMessage: message,
        hIcon: own_icon(size),
        ..Default::default()
    };
    let room = about.szTip.len() - 1;
    for (to, u) in about.szTip[..room].iter_mut().zip(tip.encode_utf16()) {
        *to = u;
    }
    // SAFETY: the record has its size in it.
    unsafe { Shell_NotifyIconW(if on { NIM_ADD } else { NIM_DELETE }, &about) };
}

/// Moves a file and never replaces another one.
pub fn move_file(from: &str, to: &str) -> Result<()> {
    // SAFETY: both texts end in a zero.
    let ok = unsafe { MoveFileExW(wide_path(from.as_bytes()).as_ptr(), wide_path(to.as_bytes()).as_ptr(), 0) };
    if ok != 0 { Ok(()) } else { Err(Error::last_os_error()) }
}

pub const TEXT: u32 = CF_UNICODETEXT as u32;
pub const FILES: u32 = CF_HDROP as u32;

/// The number of a kind of data that has a name.
pub fn clipboard_format(name: &str) -> u32 {
    // SAFETY: the text ends in a zero.
    unsafe { RegisterClipboardFormatW(wide(name).as_ptr()) }
}

/// Memory for the clipboard, which is given back unless the clipboard took it.
struct Block(*mut c_void);

impl Block {
    fn new(b: &[u8]) -> Option<Block> {
        // SAFETY: the memory is as long as what is copied there, and is ours.
        unsafe {
            let m = Block(GlobalAlloc(GMEM_MOVEABLE, b.len()));
            let at = if m.0.is_null() { null_mut() } else { GlobalLock(m.0) };
            if at.is_null() {
                return None;
            }
            std::ptr::copy_nonoverlapping(b.as_ptr(), at.cast(), b.len());
            GlobalUnlock(m.0);
            Some(m)
        }
    }
}

impl Drop for Block {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: the memory is ours.
            unsafe { GlobalFree(self.0) };
        }
    }
}

/// Puts all of these on the clipboard, or leaves it as it was.
pub fn set_clipboard(h: Hwnd, parts: &[(u32, Vec<u8>)]) {
    // Everything is ready before what the clipboard holds now is thrown away.
    let ready: Option<Vec<Block>> = parts.iter().map(|p| Block::new(&p.1)).collect();
    let Some(ready) = ready else { return };
    // SAFETY: the clipboard is open between the two calls, and owns the memory it takes.
    unsafe {
        if OpenClipboard(h.raw()) == 0 {
            return;
        }
        EmptyClipboard();
        for ((format, _), m) in parts.iter().zip(ready) {
            if !SetClipboardData(*format, m.0).is_null() {
                std::mem::forget(m);
            }
        }
        CloseClipboard();
    }
}
