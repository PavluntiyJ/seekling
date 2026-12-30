//! The Windows calls, each behind a function that is safe to call. Files are opened by the standard library, so a handle is
//! closed when its `File` is dropped.
#![allow(unsafe_code)]

use std::ffi::OsString;
use std::fs::{File, OpenOptions};
use std::io::{Error, Result};
use std::mem::{size_of, zeroed};
use std::os::windows::prelude::*;
use std::ptr::{null, null_mut};
use windows_sys::Wdk::Storage::FileSystem::{FileHardLinkInformation, NtQueryInformationFile};
use windows_sys::Win32::Foundation::{FILETIME, INVALID_HANDLE_VALUE, SYSTEMTIME};
use windows_sys::Win32::Globalization::{GetACP, WC_NO_BEST_FIT_CHARS, WideCharToMultiByte};
use windows_sys::Win32::Storage::FileSystem::*;
use windows_sys::Win32::System::IO::{DeviceIoControl, IO_STATUS_BLOCK};
use windows_sys::Win32::System::LibraryLoader::{LOAD_LIBRARY_SEARCH_SYSTEM32, SetDefaultDllDirectories};
use windows_sys::Win32::System::Memory::{
    CreateFileMappingW, FILE_MAP_READ, MEMORY_MAPPED_VIEW_ADDRESS, MapViewOfFile, PAGE_READONLY, UnmapViewOfFile,
};
use windows_sys::Win32::System::ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX};
use windows_sys::Win32::System::Threading::GetCurrentProcess;
use windows_sys::Win32::System::Time::{GetTimeZoneInformation, SystemTimeToTzSpecificLocalTime, TzSpecificLocalTimeToSystemTime};

pub const SHARE_ALL: u32 = FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE;
/// What opens a folder.
pub const BACKUP: u32 = FILE_FLAG_BACKUP_SEMANTICS;
/// What opens a link and not what it leads to.
pub const ITSELF: u32 = FILE_FLAG_OPEN_REPARSE_POINT;

/// Memory for an answer, at an address that suits every kind of it.
#[repr(C, align(8))]
pub struct Block<const N: usize>(pub [u8; N]);

impl<const N: usize> Block<N> {
    pub fn new() -> Block<N> {
        Block([0; N])
    }
}

/// What a call that failed left behind.
pub fn code(e: &Error) -> u32 {
    e.raw_os_error().unwrap_or(0).cast_unsigned()
}

fn told<T>(ok: bool, answer: T) -> Result<T> {
    if ok { Ok(answer) } else { Err(Error::last_os_error()) }
}

/// A name for Windows, which ends in a zero.
pub fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

/// UTF-16 from UTF-8 that may hold halves of surrogate pairs, which Windows allows in names. What is neither becomes U+FFFD.
fn push_wide(out: &mut Vec<u16>, mut text: &[u8]) {
    while !text.is_empty() {
        let (good, bad) = match std::str::from_utf8(text) {
            Ok(all) => (all, 0),
            Err(e) => (std::str::from_utf8(&text[..e.valid_up_to()]).unwrap_or_default(), e.error_len().unwrap_or(text.len())),
        };
        out.extend(good.encode_utf16());
        text = &text[good.len()..];
        if let [0xED, b @ 0xA0..=0xBF, c @ 0x80..=0xBF, ..] = *text {
            out.push(0xD000 | u16::from(b & 0x3F) << 6 | u16::from(c & 0x3F));
            text = &text[3..];
        } else if bad > 0 {
            out.push(0xFFFD);
            text = &text[bad.min(text.len())..];
        }
    }
}

/// A wide path that ends in a zero, with the `\\?\` prefix, or `\\?\UNC\` for one on a server. So length limits don't apply,
/// and Windows takes every name as it is.
pub fn wide_path(path: &[u8]) -> Vec<u16> {
    let mut out = Vec::with_capacity(path.len() + 9);
    match path {
        [b'\\', b'\\', b'?' | b'.', b'\\', ..] => push_wide(&mut out, path),
        // `\\server` goes on as `\\?\UNC\server`.
        [b'\\', b'\\', ..] => {
            push_wide(&mut out, br"\\?\UNC");
            push_wide(&mut out, &path[1..]);
        }
        _ => {
            push_wide(&mut out, br"\\?\");
            push_wide(&mut out, path);
        }
    }
    out.push(0);
    out
}

/// Opens what is at a path.
pub fn open(path: &[u8], access: u32, share: u32, flags: u32) -> Result<File> {
    let w = wide_path(path);
    OpenOptions::new().access_mode(access).share_mode(share).custom_flags(flags).open(OsString::from_wide(&w[..w.len() - 1]))
}

/// Opens a drive such as `C:` itself, and not the folder at its top.
pub fn open_drive(label: &str, access: u32, flags: u32) -> Result<File> {
    OpenOptions::new().access_mode(access).share_mode(SHARE_ALL).custom_flags(flags).open(format!(r"\\.\{label}"))
}

/// Asks a driver, and says how many bytes it answered.
pub fn ioctl<const N: usize>(h: &File, what: u32, ask: &[u8], out: &mut Block<N>) -> Result<usize> {
    let mut got = 0;
    let p = out.0.as_mut_ptr().cast();
    // SAFETY: both buffers are as long as they are said to be, and the handle doesn't work overlapped.
    let ok = unsafe { DeviceIoControl(h.as_raw_handle(), what, ask.as_ptr().cast(), ask.len() as u32, p, N as u32, &mut got, null_mut()) };
    told(ok != 0, got as usize)
}

/// What Windows knows about an open file or folder. Each call for a listing brings the next part of it.
pub fn info<const N: usize>(h: &File, class: FILE_INFO_BY_HANDLE_CLASS, out: &mut Block<N>) -> Result<()> {
    // SAFETY: the buffer is as long as it is said to be, and at an address for eight-byte numbers.
    told(unsafe { GetFileInformationByHandleEx(h.as_raw_handle(), class, out.0.as_mut_ptr().cast(), N as u32) } != 0, ())
}

/// The folder and name of every link of a file. What is behind them in `out` is from another answer.
pub fn hard_links<'a, const N: usize>(h: &File, out: &'a mut Block<N>) -> Option<&'a [u8]> {
    // SAFETY: a status block may be all zeros.
    let mut io: IO_STATUS_BLOCK = unsafe { zeroed() };
    // SAFETY: as in `info`.
    let ok =
        unsafe { NtQueryInformationFile(h.as_raw_handle(), &mut io, out.0.as_mut_ptr().cast(), N as u32, FileHardLinkInformation) == 0 };
    if ok { out.0.get(..io.Information) } else { None }
}

/// The attributes, size and times of a file.
pub struct Basic(BY_HANDLE_FILE_INFORMATION);

fn both(high: u32, low: u32) -> u64 {
    u64::from(high) << 32 | u64::from(low)
}
fn ticks(t: FILETIME) -> u64 {
    both(t.dwHighDateTime, t.dwLowDateTime)
}

impl Basic {
    pub fn of(h: &File) -> Option<Basic> {
        // SAFETY: the record may be all zeros, and Windows fills it in.
        unsafe {
            let mut b = zeroed();
            (GetFileInformationByHandle(h.as_raw_handle(), &mut b) != 0).then_some(Basic(b))
        }
    }
    pub fn attrs(&self) -> u32 {
        self.0.dwFileAttributes
    }
    pub fn size(&self) -> u64 {
        both(self.0.nFileSizeHigh, self.0.nFileSizeLow)
    }
    pub fn made(&self) -> u64 {
        ticks(self.0.ftCreationTime)
    }
    pub fn read(&self) -> u64 {
        ticks(self.0.ftLastAccessTime)
    }
    pub fn changed(&self) -> u64 {
        ticks(self.0.ftLastWriteTime)
    }
    #[cfg(test)]
    pub fn links(&self) -> u32 {
        self.0.nNumberOfLinks
    }
    #[cfg(test)]
    pub fn id(&self) -> (u32, u64) {
        (self.0.dwVolumeSerialNumber, both(self.0.nFileIndexHigh, self.0.nFileIndexLow))
    }
}

/// Opens a file by its number on the volume of `h`, to ask about it.
pub fn open_id(h: &File, id: u64) -> Result<File> {
    let what = FILE_ID_DESCRIPTOR {
        dwSize: size_of::<FILE_ID_DESCRIPTOR>() as u32,
        Type: FileIdType,
        Anonymous: FILE_ID_DESCRIPTOR_0 { FileId: id.cast_signed() },
    };
    // SAFETY: the descriptor is whole, and a handle that is valid belongs to nobody else.
    unsafe {
        let f = OpenFileById(h.as_raw_handle(), &what, FILE_READ_ATTRIBUTES, SHARE_ALL, null(), BACKUP | ITSELF);
        if f == INVALID_HANDLE_VALUE { Err(Error::last_os_error()) } else { Ok(File::from_raw_handle(f)) }
    }
}

/// What a folder says about the one name in it that `path` has. The path must hold no wildcard.
pub struct Listed {
    pub attrs: u32,
    pub tag: u32,
    pub size: u64,
    pub changed: u64,
    /// The name as it is on the disk, as UTF-16 in bytes.
    pub name: Vec<u8>,
}

pub fn find(path: &[u8]) -> Result<Listed> {
    // SAFETY: the path ends in a zero, the record may be all zeros, and the handle is closed once.
    let d: WIN32_FIND_DATAW = unsafe {
        let mut d = zeroed();
        let h = FindFirstFileW(wide_path(path).as_ptr(), &mut d);
        if h == INVALID_HANDLE_VALUE {
            return Err(Error::last_os_error());
        }
        FindClose(h);
        d
    };
    Ok(Listed {
        attrs: d.dwFileAttributes,
        tag: d.dwReserved0,
        size: both(d.nFileSizeHigh, d.nFileSizeLow),
        changed: ticks(d.ftLastWriteTime),
        name: d.cFileName.iter().take_while(|&&u| u != 0).flat_map(|u| u.to_le_bytes()).collect(),
    })
}

/// The letters in use, as bits.
pub fn drives() -> u32 {
    // SAFETY: takes nothing.
    unsafe { GetLogicalDrives() }
}

/// What kind of drive a label such as `C:` stands for.
pub fn drive_type(label: &str) -> u32 {
    // SAFETY: the path ends in a zero.
    unsafe { GetDriveTypeW(wide(&format!("{label}\\")).as_ptr()) }
}

/// The text before the first zero.
pub fn until_zero(b: &[u16]) -> String {
    String::from_utf16_lossy(b.split(|&u| u == 0).next().unwrap_or_default())
}

/// What a drive letter stands for.
pub fn device_of(label: &str) -> Option<String> {
    let mut b = [0; 1024];
    // SAFETY: the name ends in a zero, and the buffer is as long as it is said to be.
    let n = unsafe { QueryDosDeviceW(wide(label).as_ptr(), b.as_mut_ptr(), b.len() as u32) };
    (n != 0).then(|| until_zero(&b))
}

/// The serial number and the file system of a drive.
pub fn volume_info(label: &str) -> Option<(u32, String)> {
    let (mut serial, mut fs) = (0, [0; 32]);
    let root = wide(&format!("{label}\\"));
    // SAFETY: the path ends in a zero, the buffer is as long as it is said to be, and what isn't wanted may be null.
    let ok = unsafe {
        GetVolumeInformationW(root.as_ptr(), null_mut(), 0, &mut serial, null_mut(), null_mut(), fs.as_mut_ptr(), fs.len() as u32)
    };
    (ok != 0).then(|| (serial, until_zero(&fs)))
}

/// The code page of the system for programs that don't know Unicode.
pub fn own_page() -> u32 {
    // SAFETY: takes nothing.
    unsafe { GetACP() }
}

/// A character in one code page, or nothing if it isn't there. Letters that only look alike don't count.
pub fn in_page(page: u32, c: char) -> Option<Vec<u8>> {
    let mut units = [0; 2];
    let w = c.encode_utf16(&mut units);
    let (mut b, mut lost) = ([0u8; 32], 0);
    // SAFETY: both buffers are as long as they are said to be.
    let n = unsafe {
        WideCharToMultiByte(page, WC_NO_BEST_FIT_CHARS, w.as_ptr(), w.len() as i32, b.as_mut_ptr(), b.len() as i32, null(), &mut lost)
    };
    if n <= 0 || lost != 0 { None } else { Some(b[..n as usize].to_vec()) }
}

/// (working set, private bytes) of this process.
pub fn memory() -> (u64, u64) {
    // SAFETY: the longer record starts like the one in the signature, and its length says which it is.
    unsafe {
        let mut b: PROCESS_MEMORY_COUNTERS_EX = zeroed();
        b.cb = size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32;
        K32GetProcessMemoryInfo(GetCurrentProcess(), (&raw mut b).cast(), b.cb);
        (b.WorkingSetSize as u64, b.PrivateUsage as u64)
    }
}

/// Seconds to add to UTC for local time, daylight saving included.
pub fn utc_offset() -> i64 {
    // SAFETY: the record may be all zeros, and Windows fills it in.
    let (kind, z) = unsafe {
        let mut z = zeroed();
        (GetTimeZoneInformation(&mut z), z)
    };
    let extra = if kind == 2 { z.DaylightBias } else { z.StandardBias };
    -i64::from(z.Bias + extra) * 60
}

fn system_time([year, month, week_day, day, hour, minute, second, ms]: [u16; 8]) -> SYSTEMTIME {
    SYSTEMTIME {
        wYear: year,
        wMonth: month,
        wDayOfWeek: week_day,
        wDay: day,
        wHour: hour,
        wMinute: minute,
        wSecond: second,
        wMilliseconds: ms,
    }
}

fn fields(t: SYSTEMTIME) -> [u16; 8] {
    [t.wYear, t.wMonth, t.wDayOfWeek, t.wDay, t.wHour, t.wMinute, t.wSecond, t.wMilliseconds]
}

/// The local time at a UTC time, by the rules that held on that day: year, month, day of the week, day, hour, minute, second and
/// millisecond.
pub fn local_time(utc: [u16; 8]) -> Option<[u16; 8]> {
    let mut t = system_time([0; 8]);
    // SAFETY: both records are whole. No time zone means the one of the system.
    (unsafe { SystemTimeToTzSpecificLocalTime(null(), &system_time(utc), &mut t) } != 0).then(|| fields(t))
}

/// The other way round.
pub fn utc_time(local: [u16; 8]) -> Option<[u16; 8]> {
    let mut t = system_time([0; 8]);
    // SAFETY: as above.
    (unsafe { TzSpecificLocalTimeToSystemTime(null(), &system_time(local), &mut t) } != 0).then(|| fields(t))
}

/// Shows `f` a whole file without reading it into memory of our own. Nobody can write to the file meanwhile.
pub fn with_mapped<T>(path: &str, f: impl FnOnce(&[u8]) -> T) -> Result<T> {
    struct View(MEMORY_MAPPED_VIEW_ADDRESS);
    impl Drop for View {
        fn drop(&mut self) {
            // SAFETY: the view is mapped, and no slice of it is left.
            unsafe { UnmapViewOfFile(self.0) };
        }
    }
    let file = OpenOptions::new().read(true).share_mode(FILE_SHARE_READ | FILE_SHARE_DELETE).open(path)?;
    let len = usize::try_from(file.metadata()?.len()).map_err(Error::other)?;
    // Nothing can't be mapped.
    if len == 0 {
        return Ok(f(&[]));
    }
    // SAFETY: the file is open. A handle that isn't null is new and belongs to nobody else.
    let map = unsafe {
        let h = CreateFileMappingW(file.as_raw_handle(), null(), PAGE_READONLY, 0, 0, null());
        if h.is_null() {
            return Err(Error::last_os_error());
        }
        OwnedHandle::from_raw_handle(h)
    };
    // SAFETY: the handle is one of a mapping.
    let at = unsafe { MapViewOfFile(map.as_raw_handle(), FILE_MAP_READ, 0, 0, len) };
    if at.Value.is_null() {
        return Err(Error::last_os_error());
    }
    let view = View(at);
    // SAFETY: that many bytes are mapped until `view` is dropped. The file is open without sharing it for writing, so they stay.
    Ok(f(unsafe { std::slice::from_raw_parts(view.0.Value.cast(), len) }))
}

/// Loads DLLs by name only from System32, not from the program's folder.
pub fn harden() {
    // SAFETY: takes a number.
    unsafe { SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_SYSTEM32) };
}
