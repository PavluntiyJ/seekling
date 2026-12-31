//! Explorer's own code, which comes as COM objects: its menu for files, deleting, and dragging. The calls go through the tables of methods
//! that `windows-sys` leaves out.

use super::{Hwnd, Menu, none};
use seekling_native::wide;
use std::ffi::c_void;
use std::ptr::{NonNull, null, null_mut};
use windows_sys::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance};
use windows_sys::Win32::System::Ole::{DROPEFFECT_COPY, DROPEFFECT_LINK, DROPEFFECT_MOVE, OleInitialize, OleUninitialize};
use windows_sys::Win32::UI::Shell::Common::ITEMIDLIST;
use windows_sys::Win32::UI::Shell::*;
use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use windows_sys::core::GUID;

const CONTEXT_MENU: GUID = GUID::from_u128(0x000214E4_0000_0000_C000_000000000046);
const DATA_OBJECT: GUID = GUID::from_u128(0x0000010E_0000_0000_C000_000000000046);
const FILE_OPERATION: GUID = GUID::from_u128(0x947AAB5F_0A5C_4C13_B4D6_4BF7836FC9F8);

type This = *mut c_void;

/// COM for this thread, and what dragging files needs on top of it.
pub struct Ole(());

impl Ole {
    pub fn new() -> Ole {
        // SAFETY: `drop` is the other half.
        unsafe { OleInitialize(null()) };
        Ole(())
    }
}

impl Drop for Ole {
    fn drop(&mut self) {
        // SAFETY: the other half of `new`.
        unsafe { OleUninitialize() };
    }
}

/// An object that is let go of when this is dropped.
struct Object(NonNull<c_void>);

impl Object {
    /// Takes the object that a call gives away.
    fn from(call: impl FnOnce(*mut This) -> i32) -> Option<Object> {
        let mut out = null_mut();
        let done = call(&mut out);
        NonNull::new(out).filter(|_| done >= 0).map(Object)
    }

    /// The method in a place of the object's table.
    ///
    /// # Safety
    /// `F` must be the type of that method.
    unsafe fn method<F: Copy>(&self, place: usize) -> F {
        const { assert!(size_of::<F>() == size_of::<This>()) };
        // SAFETY: an object starts with the address of its table, and that is one of functions.
        unsafe { self.0.cast::<*const F>().read().add(place).read() }
    }
}

impl Drop for Object {
    fn drop(&mut self) {
        // SAFETY: IUnknown::Release has this place in every object, and this is the last use of ours.
        unsafe { self.method::<unsafe extern "system" fn(This) -> u32>(2)(self.0.as_ptr()) };
    }
}

/// Explorer's own name for a file.
struct Id(*mut ITEMIDLIST);

impl Id {
    fn new(path: &str) -> Option<Id> {
        // SAFETY: the text ends in a zero.
        let id = unsafe { ILCreateFromPathW(wide(path).as_ptr()) };
        (!id.is_null()).then_some(Id(id))
    }
}

impl Drop for Id {
    fn drop(&mut self) {
        // SAFETY: the name is ours.
        unsafe { ILFree(self.0) };
    }
}

fn ids(files: &[String]) -> Vec<Id> {
    files.iter().filter_map(|f| Id::new(f)).collect()
}
fn pointers(ids: &[Id]) -> Vec<*const ITEMIDLIST> {
    ids.iter().map(|id| id.0.cast_const()).collect()
}

/// Explorer's list of some files.
fn items(ids: &[Id]) -> Option<Object> {
    let all = pointers(ids);
    if all.is_empty() {
        return None;
    }
    // SAFETY: there are as many names as the call is told.
    Object::from(|out| unsafe { SHCreateShellItemArrayFromIDLists(all.len() as u32, all.as_ptr(), out) })
}

/// What a list of files offers: something to drag, or a menu.
fn offered(ids: &[Id], what: &GUID, kind: &GUID) -> Option<Object> {
    type BindToHandler = unsafe extern "system" fn(This, This, *const GUID, *const GUID, *mut This) -> i32;
    let list = items(ids)?;
    // SAFETY: IShellItemArray::BindToHandler.
    Object::from(|out| unsafe { list.method::<BindToHandler>(3)(list.0.as_ptr(), null_mut(), what, kind, out) })
}

/// Opens the folder of a file with the file selected.
pub fn reveal(path: &str) {
    if let Some(id) = Id::new(path) {
        // SAFETY: without files of its own the call takes the last part of the name.
        unsafe { SHOpenFolderAndSelectItems(id.0, 0, null(), 0) };
    }
}

/// The highest number an entry of Explorer's menu may have.
const LAST_ENTRY: usize = 0x7FFF;

/// The command an entry stands for: they count from 0 and entries from 1.
fn verb_of(entry: usize) -> Option<usize> {
    if entry > LAST_ENTRY { None } else { entry.checked_sub(1) }
}

#[test]
fn only_entries_with_a_number_they_were_given_are_run() {
    assert_eq!([0, 1, LAST_ENTRY, LAST_ENTRY + 1, usize::MAX].map(verb_of), [None, Some(0), Some(LAST_ENTRY - 1), None, None]);
}

/// Explorer's own menu for some files.
pub struct FileMenu(Object);

impl FileMenu {
    /// Files of one folder give the full menu. For those of several folders only the desktop, which everything is under, can make one.
    pub fn new(h: Hwnd, files: &[String]) -> Option<FileMenu> {
        type GetUIObjectOf =
            unsafe extern "system" fn(This, *mut c_void, u32, *const *const ITEMIDLIST, *const GUID, *mut u32, *mut This) -> i32;
        let ids = ids(files);
        // Not for some of them only: the menu can delete.
        if ids.len() != files.len() {
            return None;
        }
        if let Some(menu) = offered(&ids, &BHID_SFUIObject, &CONTEXT_MENU) {
            return Some(FileMenu(menu));
        }
        if files.len() < 2 {
            return None;
        }
        // SAFETY: gives an object away.
        let desk = Object::from(|out| unsafe { SHGetDesktopFolder(out) })?;
        let all = pointers(&ids);
        // SAFETY: IShellFolder::GetUIObjectOf, and there are as many names as it is told.
        let menu = Object::from(|out| unsafe {
            desk.method::<GetUIObjectOf>(10)(desk.0.as_ptr(), h.raw(), all.len() as u32, all.as_ptr(), &CONTEXT_MENU, null_mut(), out)
        });
        menu.map(FileMenu)
    }

    /// Puts its entries into a menu, numbered from 1. Submenus that Explorer fills in late stay empty.
    pub fn fill(&self, m: &Menu) -> bool {
        type QueryContextMenu = unsafe extern "system" fn(This, *mut c_void, u32, u32, u32, u32) -> i32;
        // SAFETY: IContextMenu::QueryContextMenu.
        unsafe { self.0.method::<QueryContextMenu>(3)(self.0.0.as_ptr(), m.raw(), 0, 1, LAST_ENTRY as u32, CMF_NORMAL) >= 0 }
    }

    /// Does what the entry of that number stands for. An extension of Explorer can put in entries with any number, and what is not one of
    /// the numbers it was given would be taken for the address of a text.
    pub fn invoke(&self, h: Hwnd, entry: usize) {
        let Some(verb) = verb_of(entry) else { return };
        type InvokeCommand = unsafe extern "system" fn(This, *const CMINVOKECOMMANDINFO) -> i32;
        let about = CMINVOKECOMMANDINFO {
            cbSize: size_of::<CMINVOKECOMMANDINFO>() as u32,
            hwnd: h.raw(),
            // The entry's number in place of a text.
            lpVerb: std::ptr::without_provenance(verb),
            nShow: SW_SHOWNORMAL,
            ..Default::default()
        };
        // SAFETY: IContextMenu::InvokeCommand, and the record is there until the call is over.
        unsafe { self.0.method::<InvokeCommand>(4)(self.0.0.as_ptr(), &about) };
    }
}

/// How a deletion went.
pub struct Deleted {
    /// How many files Explorer couldn't find.
    pub missing: usize,
    /// Whether it could be tried at all. Windows itself tells the user about any file it couldn't delete.
    pub tried: bool,
}

/// Deletes files through Explorer's own code: into the recycle bin, or for good if `forever`.
pub fn delete_files(h: Hwnd, files: &[String], forever: bool) -> Deleted {
    type SetOperationFlags = unsafe extern "system" fn(This, u32) -> i32;
    type SetOwnerWindow = unsafe extern "system" fn(This, *mut c_void) -> i32;
    type DeleteItems = unsafe extern "system" fn(This, This) -> i32;
    type PerformOperations = unsafe extern "system" fn(This) -> i32;
    let ids = ids(files);
    let missing = files.len() - ids.len();
    // SAFETY: gives an object away.
    let made = || Object::from(|out| unsafe { CoCreateInstance(&FileOperation, none(), CLSCTX_ALL, &FILE_OPERATION, out) });
    let (Some(list), Some(op)) = (items(&ids), made()) else { return Deleted { missing, tried: false } };
    // Without the folder that belongs to a saved web page, since nobody chose that. Into the bin: with undo, a warning if a file would be
    // gone for good instead, and an entry for Explorer's own undo.
    let into_bin = FOF_ALLOWUNDO | FOF_WANTNUKEWARNING;
    let how = if forever { 0 } else { into_bin | FOFX_RECYCLEONDELETE | FOFX_ADDUNDORECORD } | FOF_NO_CONNECTED_ELEMENTS;
    let this = op.0.as_ptr();
    // SAFETY: the methods of IFileOperation with those numbers.
    unsafe {
        op.method::<SetOperationFlags>(5)(this, how);
        op.method::<SetOwnerWindow>(9)(this, h.raw());
        if op.method::<DeleteItems>(19)(this, list.0.as_ptr()) >= 0 {
            op.method::<PerformOperations>(21)(this);
        }
    }
    Deleted { missing, tried: true }
}

/// Lets the user drag files to another program: to copy, move or link, as the target and the keys say. All of them or none.
pub fn drag_files(h: Hwnd, files: &[String]) {
    let ids = ids(files);
    if ids.len() != files.len() {
        return;
    }
    let Some(data) = offered(&ids, &BHID_DataObject, &DATA_OBJECT) else { return };
    let mut did = 0;
    let allowed = DROPEFFECT_COPY | DROPEFFECT_MOVE | DROPEFFECT_LINK;
    // SAFETY: the object is what is dragged, and the shell brings the other half itself.
    unsafe { SHDoDragDrop(h.raw(), data.0.as_ptr(), null_mut(), allowed, &mut did) };
}
