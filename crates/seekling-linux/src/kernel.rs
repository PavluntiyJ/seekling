//! The calls to the system that the standard library doesn't have. All `unsafe` code of this crate is here, and nothing that is
//! handed out can be used in a wrong way.
#![allow(unsafe_code)]

use std::ffi::{CStr, CString};
use std::fs::File;
use std::io::{self, Read, Write};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};

unsafe extern "C" {
    /// Reads which time zone is set. The `libc` crate leaves it out.
    fn tzset();
}

/// A new descriptor that a call gave, or its error.
fn owned(fd: RawFd) -> io::Result<File> {
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: a call has just made this descriptor, and nobody else knows of it.
    Ok(File::from(unsafe { OwnedFd::from_raw_fd(fd) }))
}

/// What a watched folder reports: files written and closed, attributes, names that come and go, and its own end. Not every single
/// write, since a program that writes all the time would keep the index busy.
pub(crate) const WATCHED: u32 = libc::IN_ATTRIB | libc::IN_CLOSE_WRITE | NAMES | libc::IN_DELETE_SELF | libc::IN_MOVE_SELF;
/// A name came or went.
pub const NAMES: u32 = libc::IN_MOVED_FROM | libc::IN_MOVED_TO | libc::IN_CREATE | libc::IN_DELETE;
/// Only a folder itself, not through a link, and nothing about files that have no name any more.
const CAREFUL: u32 = libc::IN_ONLYDIR | libc::IN_DONT_FOLLOW | libc::IN_EXCL_UNLINK;
/// On top of whatever else the folder is watched for.
const GUARDED: u32 = NAMES | libc::IN_ONLYDIR | libc::IN_MASK_ADD;

/// One report: which watch, what happened, and to what name in the folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Report {
    pub wd: i32,
    pub mask: u32,
    pub name: Vec<u8>,
}

/// Where watches report to.
#[derive(Debug)]
pub struct Notify(File);

impl Notify {
    pub fn new() -> io::Result<Notify> {
        // SAFETY: takes only a number.
        owned(unsafe { libc::inotify_init1(libc::IN_NONBLOCK | libc::IN_CLOEXEC) }).map(Notify)
    }

    fn add(&self, path: &[u8], mask: u32) -> Option<i32> {
        let path = CString::new(path).ok()?;
        // SAFETY: the descriptor is open, and the path ends in a zero and lives until the call is over.
        let wd = unsafe { libc::inotify_add_watch(self.0.as_raw_fd(), path.as_ptr(), mask) };
        (wd >= 0).then_some(wd)
    }

    /// Starts watching one folder. Nothing if it can't be, above all when the user's watches are used up.
    pub fn watch(&self, path: &[u8]) -> Option<i32> {
        self.add(path, WATCHED | CAREFUL)
    }

    /// Has only the names in a folder watched, on top of what it is watched for already.
    pub fn guard(&self, path: &[u8]) -> Option<i32> {
        self.add(path, GUARDED)
    }

    pub fn forget(&self, wd: i32) {
        // SAFETY: takes only numbers. One that is no watch any more is an error, which doesn't matter.
        unsafe { libc::inotify_rm_watch(self.0.as_raw_fd(), wd) };
    }

    /// Everything that was reported since the last time, without waiting.
    pub fn fetch(&self) -> Vec<Report> {
        let mut out = Vec::new();
        let mut b = vec![0; 65536];
        for _ in 0..64 {
            match (&self.0).read(&mut b) {
                Ok(n) if n > 0 => out.append(&mut reports(&b[..n])),
                _ => break,
            }
        }
        out
    }
}

/// Reads the records that inotify gives. One that makes no sense ends them, since nothing after it can be found.
pub fn reports(mut b: &[u8]) -> Vec<Report> {
    let mut out = Vec::new();
    while let Some((head, rest)) = b.split_first_chunk::<16>() {
        let word = |at: usize| u32::from_ne_bytes([head[at], head[at + 1], head[at + 2], head[at + 3]]);
        let Some((name, rest)) = rest.split_at_checked(word(12) as usize) else { break };
        let name = name.split(|&c| c == 0).next().unwrap_or_default().to_vec();
        out.push(Report { wd: word(0).cast_signed(), mask: word(4), name });
        b = rest;
    }
    out
}

/// Something to wake a thread with that waits in `wait`.
#[derive(Debug)]
pub struct Bell(File);

impl Bell {
    pub fn new() -> io::Result<Bell> {
        // SAFETY: takes only numbers.
        owned(unsafe { libc::eventfd(0, libc::EFD_NONBLOCK | libc::EFD_CLOEXEC) }).map(Bell)
    }

    pub fn ring(&self) {
        // It fails only when the bell has been rung too often to count, and then it still rings.
        let _ = (&self.0).write(&1u64.to_ne_bytes());
    }
}

/// Waits until the bell rings or something is reported, or for `ms`, for ever if that is less than zero. Quiets the bell.
pub fn wait(bell: &Bell, notify: Option<&Notify>, ms: i32) {
    let ask = |fd| libc::pollfd { fd, events: libc::POLLIN, revents: 0 };
    // A descriptor less than zero stands for nothing to wait for.
    let mut fds = [ask(bell.0.as_raw_fd()), ask(notify.map_or(-1, |n| n.0.as_raw_fd()))];
    // SAFETY: the pointer and the count are those of one array, which lives until the call is over.
    unsafe { libc::poll(fds.as_mut_ptr(), fds.len() as libc::nfds_t, ms) };
    if fds[0].revents != 0 {
        let _ = (&bell.0).read(&mut [0; 8]);
    }
}

/// Fills `b` with the next records of an open folder and returns how many bytes they take, or 0 at the end.
pub fn next_entries(folder: &File, b: &mut [u8]) -> io::Result<usize> {
    // SAFETY: the kernel writes no more than the length it is given into the buffer, which is borrowed for that long.
    let n = unsafe { libc::syscall(libc::SYS_getdents64, folder.as_raw_fd(), b.as_mut_ptr(), b.len()) };
    if n < 0 { Err(io::Error::last_os_error()) } else { Ok((n as usize).min(b.len())) }
}

/// What a scan wants to know of a file.
#[derive(Clone, Copy, Debug)]
pub struct Facts {
    /// What it is, such as `S_IFDIR`.
    pub kind: u32,
    pub size: u64,
    /// Seconds since 1970.
    pub mtime: i64,
}

/// Asks about a name in an open folder: about the name itself, without following a link, mounting anything or having a server
/// asked for news.
pub fn facts(folder: &File, name: &CStr) -> Option<Facts> {
    let flags = libc::AT_SYMLINK_NOFOLLOW | libc::AT_NO_AUTOMOUNT | libc::AT_STATX_DONT_SYNC;
    let want = libc::STATX_TYPE | libc::STATX_MTIME | libc::STATX_SIZE;
    // SAFETY: the struct holds nothing but numbers, for which zeros are valid.
    let mut st: libc::statx = unsafe { std::mem::zeroed() };
    // SAFETY: the name ends in a zero, and both it and the struct live until the call is over.
    let failed = unsafe { libc::statx(folder.as_raw_fd(), name.as_ptr(), flags, want, &raw mut st) } != 0;
    (!failed).then(|| Facts { kind: u32::from(st.stx_mode) & libc::S_IFMT, size: st.stx_size, mtime: st.stx_mtime.tv_sec })
}

/// How far local time was ahead of UTC at this time, in seconds.
pub fn zone_offset(unix: i64) -> i64 {
    // SAFETY: the struct holds numbers and one pointer, for which zeros are valid.
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    // SAFETY: `tzset` takes nothing, and this program never changes the environment that it reads. `localtime_r` writes only into
    // the struct it is given.
    let done = unsafe {
        tzset();
        libc::localtime_r(&raw const unix, &raw mut tm)
    };
    if done.is_null() { 0 } else { tm.tm_gmtoff }
}
