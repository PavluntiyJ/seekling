//! Watches a drive without a change journal while the program runs. Nothing is missed as long as somebody fetches the reports
//! before the buffer is full, and when it was full Windows says so.
#![allow(unsafe_code)]

use crate::scan::is_link;
use crate::u32_at;
use crate::volume::is_far;
use crate::win32::*;
use seekling_engine::ntfs::{flags_of, name_utf8, unix_time};
use seekling_engine::{Event, Fact, reported};
use std::fs::File;
use std::io::Error;
use std::os::windows::prelude::*;
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::time::Duration;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Storage::FileSystem::*;
use windows_sys::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};
use windows_sys::Win32::System::Ioctl::IOCTL_STORAGE_QUERY_PROPERTY;
use windows_sys::Win32::System::Memory::{MEM_COMMIT, MEM_RELEASE, MEM_RESERVE, PAGE_READWRITE, VirtualAlloc, VirtualFree};
use windows_sys::Win32::System::Threading::{CreateEventW, WaitForMultipleObjects, WaitForSingleObject};
use windows_sys::Win32::System::WindowsProgramming::DRIVE_FIXED;

/// How much can happen between two looks: some 10,000 reports.
const ROOM: usize = 1_048_576;
/// The most a server takes.
const FAR_ROOM: usize = 65_536;
/// Where the reports begin.
const REPORTS: usize = 64;

/// The watching of a folder and everything below it.
///
/// Windows writes into `mem` on its own, at any moment until the watching is over: the state of the call first, and the reports
/// from byte 64 on. So the memory is no buffer that Rust knows of, and `close` lets go of it only after Windows has.
pub struct Eye {
    pub(crate) dir: Option<File>,
    pub(crate) event: Option<OwnedHandle>,
    /// `REPORTS + room` bytes, or null once the eye is closed.
    pub(crate) mem: *mut u8,
    room: usize,
    armed: bool,
}

// SAFETY: the memory belongs to this eye alone. Windows ends the call of a thread that ends, which `look` then sees as the end of the
// watching, so an eye should stay with the thread that opened it; memory is safe either way.
unsafe impl Send for Eye {}

/// Starts watching a folder such as `F:\` and everything below it.
pub fn watch(root: &str) -> Option<Eye> {
    let room = if is_far(root) { FAR_ROOM } else { ROOM };
    let dir = open(root.as_bytes(), FILE_LIST_DIRECTORY, SHARE_ALL, BACKUP | FILE_FLAG_OVERLAPPED).ok()?;
    // SAFETY: a handle that isn't null is new and belongs to nobody else.
    let event = unsafe {
        let h = CreateEventW(null(), 1, 0, null());
        if h.is_null() {
            return None;
        }
        OwnedHandle::from_raw_handle(h)
    };
    // SAFETY: asks for new memory.
    let mem = unsafe { VirtualAlloc(null(), REPORTS + room, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE) };
    let mut e = Eye { dir: Some(dir), event: Some(event), mem: mem.cast(), room, armed: false };
    (!mem.is_null() && e.arm()).then_some(e)
}

/// What was reported since the last look.
#[derive(Debug, Default)]
pub struct Seen {
    pub events: Vec<Event>,
    /// More happened than fits, so some of it is unknown.
    pub missed: bool,
    /// The watching is over, for instance because the drive is gone. The eye is closed.
    pub over: bool,
}

impl Eye {
    pub fn is_open(&self) -> bool {
        !self.mem.is_null()
    }

    /// Is set when there is something to look at. For `wait_for`.
    pub fn event(&self) -> Option<BorrowedHandle<'_>> {
        self.event.as_ref().map(AsHandle::as_handle)
    }

    /// Asks for the next reports. Windows gathers what happens until then.
    fn arm(&mut self) -> bool {
        let (Some(dir), Some(event)) = (&self.dir, &self.event) else { return false };
        let what = FILE_NOTIFY_CHANGE_FILE_NAME
            | FILE_NOTIFY_CHANGE_DIR_NAME
            | FILE_NOTIFY_CHANGE_ATTRIBUTES
            | FILE_NOTIFY_CHANGE_SIZE
            | FILE_NOTIFY_CHANGE_LAST_WRITE;
        let state: *mut OVERLAPPED = self.mem.cast();
        // SAFETY: nothing is armed, so the memory is ours until the call. It is large enough for the state and the reports, begins
        // at a page, and stays until Windows is done with it.
        self.armed = unsafe {
            state.write(OVERLAPPED { hEvent: event.as_raw_handle(), ..Default::default() });
            let to = self.mem.add(REPORTS).cast();
            ReadDirectoryChangesW(dir.as_raw_handle(), to, self.room as u32, 1, what, null_mut(), state, None) != 0
        };
        self.armed
    }

    /// How many bytes were reported, or why there are none.
    fn result(&self) -> Result<usize, u32> {
        let Some(dir) = &self.dir else { return Err(0) };
        let mut got = 0;
        // SAFETY: the state is in memory that is still there, and the call only reads it.
        let ok = unsafe { GetOverlappedResult(dir.as_raw_handle(), self.mem.cast(), &mut got, 0) };
        if ok == 0 { Err(code(&Error::last_os_error())) } else { Ok(got as usize) }
    }

    /// Ends the watching. An eye that is closed already stays so.
    pub fn close(&mut self) {
        let mut free = true;
        if let (true, Some(dir), Some(event)) = (self.armed, &self.dir, &self.event) {
            // SAFETY: both handles are open, and the state is in memory that is still there.
            unsafe { CancelIoEx(dir.as_raw_handle(), self.mem.cast()) };
            // The memory is Windows' until it says that it is done, which is what the event is for. If it never does, the memory is left
            // to it.
            // SAFETY: the handle is open.
            free = unsafe { WaitForSingleObject(event.as_raw_handle(), 3000) } == WAIT_OBJECT_0;
        }
        self.armed = false;
        self.dir = None;
        let (event, mem) = (self.event.take(), std::mem::replace(&mut self.mem, null_mut()));
        if !free {
            std::mem::forget(event);
        } else if !mem.is_null() {
            // SAFETY: the memory came from `VirtualAlloc`, and Windows has finished with it.
            unsafe { VirtualFree(mem.cast(), 0, MEM_RELEASE) };
        }
    }

    /// Fetches what was reported, if anything, and goes on watching. Stops after some rounds, so that a drive where something
    /// always happens gets its turn to be brought up to date too.
    pub fn look(&mut self) -> Seen {
        let mut s = Seen::default();
        for _ in 0..16 {
            if !self.armed {
                break;
            }
            match self.result() {
                // Nothing yet.
                Err(ERROR_IO_INCOMPLETE) => return s,
                // Too much at once.
                Err(ERROR_NOTIFY_ENUM_DIR) | Ok(0) => {
                    self.armed = false;
                    s.missed = true;
                }
                Err(_) => {
                    self.armed = false;
                    break;
                }
                Ok(got) => {
                    self.armed = false;
                    // SAFETY: Windows has finished with the memory, which was zeros before it wrote there.
                    let b = unsafe { std::slice::from_raw_parts(self.mem.add(REPORTS), got.min(self.room)) };
                    s.events.append(&mut reported(b));
                }
            }
            if !self.arm() {
                break;
            }
        }
        if !self.armed {
            s.over = true;
            self.close();
        }
        s
    }
}

impl Drop for Eye {
    fn drop(&mut self) {
        self.close();
    }
}

/// Waits until something is reported to one of the `eyes`, `wake` is set, or the time is up. True if something was reported.
pub fn wait_for(wake: BorrowedHandle, eyes: &[BorrowedHandle], ms: u32) -> bool {
    let hs: Vec<HANDLE> = [&wake].into_iter().chain(eyes).take(64).map(AsRawHandle::as_raw_handle).collect();
    // SAFETY: the handles are open while they are borrowed, and there are as many as the call is told.
    let got = unsafe { WaitForMultipleObjects(hs.len() as u32, hs.as_ptr(), 0, ms) };
    // A handle that is no good fails at once, and without this the caller would go round without a pause.
    if got == WAIT_FAILED {
        std::thread::sleep(Duration::from_millis(ms.min(1000).into()));
    }
    (1..64).contains(&got)
}

/// Whether a drive may be watched. A watched drive has an open handle, and one that people pull out could not be ejected then:
/// those on USB, FireWire and card readers are left alone.
pub fn stays(label: &str) -> bool {
    if drive_type(label) != DRIVE_FIXED {
        return false;
    }
    let Ok(h) = open_drive(label, 0, 0) else { return true };
    // For the device: whether its medium can be taken out, and its bus.
    let mut b = Block::<1024>::new();
    let Ok(32..) = ioctl(&h, IOCTL_STORAGE_QUERY_PROPERTY, &[0; 12], &mut b) else { return true };
    !pulled_out(b.0[10], u32_at(&b.0, 28).cast_signed())
}

pub(crate) fn pulled_out(removable: u8, bus: STORAGE_BUS_TYPE) -> bool {
    removable != 0 || [BusType1394, BusTypeUsb, BusTypeSd, BusTypeMmc].contains(&bus)
}

/// Looks up what is at each path below `root`. Once `stop` is set the rest counts as unknown.
pub fn facts(root: &str, paths: &[String], stop: &AtomicBool) -> Vec<Fact> {
    paths.iter().map(|p| if stop.load(Relaxed) { Fact::Unknown } else { fact(root, p) }).collect()
}

fn fact(root: &str, path: &str) -> Fact {
    if path.contains(['*', '?']) {
        return Fact::Unknown;
    }
    let slash = if root.ends_with('\\') { "" } else { "\\" };
    let d = match find(format!("{root}{slash}{path}").as_bytes()) {
        Ok(d) => d,
        // Not there, or no name that could be.
        Err(e) => {
            return match code(&e) {
                ERROR_FILE_NOT_FOUND | ERROR_PATH_NOT_FOUND | ERROR_NO_MORE_FILES | ERROR_INVALID_NAME => Fact::Gone,
                _ => Fact::Unknown,
            };
        }
    };
    // The name as it is on the disk: `A` is not there if that says `a`.
    let last = path.rsplit('\\').next().unwrap_or(path);
    if name_utf8(&d.name, 0, d.name.len()).unwrap_or_default() != last.as_bytes() {
        return Fact::Gone;
    }
    Fact::Here {
        flags: flags_of(d.attrs),
        size: if d.attrs & FILE_ATTRIBUTE_DIRECTORY != 0 { 0 } else { d.size },
        mtime: unix_time(d.changed),
        link: is_link(d.attrs, d.tag),
    }
}

/// What Windows has about a file, or about the link itself if it is one. This neither reads it nor counts as an access.
fn info_of(path: &str) -> Option<Basic> {
    Basic::of(&open(path.as_bytes(), FILE_READ_ATTRIBUTES, SHARE_ALL, BACKUP | ITSELF).ok()?)
}

/// When a file was made and last read, in Unix seconds.
pub fn file_times(path: &str) -> Option<(u32, u32)> {
    info_of(path).map(|b| (unix_time(b.made()), unix_time(b.read())))
}

/// The size of a file and when it was changed, as Windows counts. Tells whether it is still the same.
pub fn file_stamp(path: &str) -> Option<(u64, u64)> {
    info_of(path).map(|b| (b.size(), b.changed()))
}
