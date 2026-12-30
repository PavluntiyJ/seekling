//! Windows' own questions for files and folders.

use super::Hwnd;
use seekling_native::{until_zero, wide};
use windows_sys::Win32::System::Com::CoTaskMemFree;
use windows_sys::Win32::UI::Controls::Dialogs::*;
use windows_sys::Win32::UI::Shell::{
    BIF_EDITBOX, BIF_NEWDIALOGSTYLE, BIF_RETURNONLYFSDIRS, BROWSEINFOW, SHBrowseForFolderW, SHGetPathFromIDListEx,
};

/// Asks for a file. `kinds` are names and patterns, each with a zero behind it. Nothing if the question was closed.
fn ask(
    h: Hwnd,
    name: &str,
    kinds: &str,
    ending: Option<&str>,
    flags: u32,
    f: unsafe extern "system" fn(*mut OPENFILENAMEW) -> i32,
) -> Option<String> {
    let mut b = [0u16; 4096];
    for (to, u) in b.iter_mut().zip(name.encode_utf16()) {
        *to = u;
    }
    let (kinds, ending) = (wide(kinds), ending.map(wide));
    let mut about = OPENFILENAMEW {
        lStructSize: size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: h.raw(),
        lpstrFilter: kinds.as_ptr(),
        nFilterIndex: 1,
        lpstrFile: b.as_mut_ptr(),
        nMaxFile: b.len() as u32,
        Flags: flags,
        lpstrDefExt: ending.as_ref().map_or(std::ptr::null(), |e| e.as_ptr()),
        ..Default::default()
    };
    // SAFETY: the record has its size in it, every text ends in a zero, the list of kinds in two, and the buffer is as long as it is said to
    // be. All are there until the call is over.
    let ok = unsafe { f(&mut about) } != 0;
    ok.then(|| until_zero(&b))
}

/// Asks where to save a list.
pub fn ask_save(h: Hwnd) -> Option<String> {
    let kinds = "Table (*.csv)\0*.csv\0File list (*.efu)\0*.efu\0Paths (*.txt)\0*.txt\0";
    // Asks before replacing, no read-only box, stays in this folder, only folders that exist.
    let flags = OFN_EXPLORER | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR | OFN_HIDEREADONLY | OFN_OVERWRITEPROMPT;
    ask(h, "list.csv", kinds, Some("csv"), flags, GetSaveFileNameW)
}

/// Asks for an `.efu` file list.
pub fn ask_efu(h: Hwnd) -> Option<String> {
    let kinds = "File list (*.efu)\0*.efu\0All files (*.*)\0*.*\0";
    let flags = OFN_EXPLORER | OFN_PATHMUSTEXIST | OFN_FILEMUSTEXIST | OFN_NOCHANGEDIR;
    ask(h, "", kinds, None, flags, GetOpenFileNameW)
}

/// Asks for a folder.
pub fn ask_folder(h: Hwnd, title: &str) -> Option<String> {
    let title = wide(title);
    let about = BROWSEINFOW {
        hwndOwner: h.raw(),
        lpszTitle: title.as_ptr(),
        // Only real folders, the newer dialog, and a field for a path, which a server that isn't listed needs.
        ulFlags: BIF_RETURNONLYFSDIRS | BIF_EDITBOX | BIF_NEWDIALOGSTYLE,
        ..Default::default()
    };
    let mut b = [0u16; 4096];
    // SAFETY: the record and its text are there until the call is over. What it gives is ours, and the buffer is as long as it is said to be.
    let ok = unsafe {
        let id = SHBrowseForFolderW(&about);
        if id.is_null() {
            return None;
        }
        let ok = SHGetPathFromIDListEx(id, b.as_mut_ptr(), b.len() as u32, 0) != 0;
        CoTaskMemFree(id.cast());
        ok
    };
    Some(until_zero(&b)).filter(|p| ok && !p.is_empty())
}
