//! The Win32 calls the window makes, each behind a function that is safe to call. Handles are plain values: Windows checks every one it
//! is given, so an old one makes a call fail and nothing worse.
#![allow(unsafe_code)]

mod com;
mod dialogs;
mod draw;
mod http;
mod list;
mod procs;
mod registry;
mod shell;
mod windows;

pub use com::*;
pub use dialogs::*;
pub use draw::*;
#[cfg(test)]
pub use http::moved_to;
pub use http::{Got, get};
pub use list::*;
pub use procs::*;
pub use registry::*;
pub use shell::*;
pub use windows::*;

use seekling_native::wide;
use std::ffi::c_void;
use std::io::{Error, Result};
use std::os::windows::io::{AsHandle, AsRawHandle, BorrowedHandle, FromRawHandle, OwnedHandle};
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::{RECT, WAIT_ABANDONED, WAIT_FAILED, WAIT_OBJECT_0};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::{CreateEventW, CreateMutexW, SetEvent, WaitForSingleObject};

/// A window. The default is none.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Hwnd(isize);

impl Hwnd {
    fn new(h: *mut c_void) -> Hwnd {
        Hwnd(h as isize)
    }
    fn raw(self) -> *mut c_void {
        self.0 as *mut c_void
    }
    pub fn is_none(self) -> bool {
        self.0 == 0
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Rect {
    pub l: i32,
    pub t: i32,
    pub r: i32,
    pub b: i32,
}

impl Rect {
    pub fn w(self) -> i32 {
        self.r - self.l
    }
    pub fn h(self) -> i32 {
        self.b - self.t
    }
    fn raw(self) -> RECT {
        RECT { left: self.l, top: self.t, right: self.r, bottom: self.b }
    }
}

impl From<RECT> for Rect {
    fn from(r: RECT) -> Rect {
        Rect { l: r.left, t: r.top, r: r.right, b: r.bottom }
    }
}

fn instance() -> *mut c_void {
    // SAFETY: asks for the program itself.
    unsafe { GetModuleHandleW(null()) }
}

/// Wakes one thread that waits for it, once.
pub struct Event(OwnedHandle);

impl Event {
    pub fn new() -> Result<Event> {
        // SAFETY: a handle that isn't null is new and belongs to nobody else.
        unsafe {
            let h = CreateEventW(null(), 0, 0, null());
            if h.is_null() { Err(Error::last_os_error()) } else { Ok(Event(OwnedHandle::from_raw_handle(h))) }
        }
    }
    pub fn set(&self) {
        // SAFETY: the handle is open.
        unsafe { SetEvent(self.0.as_raw_handle()) };
    }
    /// Waits until it is set, or that many milliseconds; `u32::MAX` is for ever.
    pub fn wait(&self, ms: u32) {
        // SAFETY: the handle is open.
        unsafe { WaitForSingleObject(self.0.as_raw_handle(), ms) };
    }
}

impl AsHandle for Event {
    fn as_handle(&self) -> BorrowedHandle<'_> {
        self.0.as_handle()
    }
}

/// What holds the one instance of a data folder.
pub struct Mutex(*mut c_void);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Held {
    /// It is ours now, or was left behind by one that ended.
    Yes,
    No,
    /// The wait itself failed, so it took no time.
    Failed,
}

impl Mutex {
    /// It is never closed: once it is held, that is until the process ends.
    pub fn new(name: &str) -> Mutex {
        // SAFETY: the name ends in a zero.
        Mutex(unsafe { CreateMutexW(null(), 0, wide(name).as_ptr()) })
    }
    pub fn wait(&self, ms: u32) -> Held {
        // SAFETY: a handle that is no good makes the call fail.
        match unsafe { WaitForSingleObject(self.0, ms) } {
            WAIT_OBJECT_0 | WAIT_ABANDONED => Held::Yes,
            WAIT_FAILED => Held::Failed,
            _ => Held::No,
        }
    }
}

/// `null_mut` for a handle of none.
fn none() -> *mut c_void {
    null_mut()
}
