//! Volumes and what is known about them without reading them.

use crate::journal::position;
use crate::win32::*;
use seekling_engine::{digest, fold_text};
use windows_sys::Win32::Storage::FileSystem::FILE_LIST_DIRECTORY;
use windows_sys::Win32::System::WindowsProgramming::{DRIVE_FIXED, DRIVE_REMOTE, DRIVE_REMOVABLE};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Volume {
    /// `C:`, or a folder path for a folder index.
    pub label: String,
    pub fs: String,
    pub serial: u64,
    pub ntfs: bool,
    /// It has a change journal this user can read.
    pub live: bool,
    /// A network drive. Nothing about it was asked, since a server that is away can take a minute to say so.
    pub net: bool,
}

/// What `Volume.fs` says for a network drive.
pub const NETWORK: &str = "network";

fn letters(bits: u32) -> impl Iterator<Item = String> {
    ('A'..='Z').enumerate().filter(move |(i, _)| bits >> i & 1 != 0).map(|(_, c)| format!("{c}:"))
}

pub fn volumes() -> Vec<Volume> {
    letters(drives()).filter_map(|label| volume(&label)).collect()
}

/// What tells one share from another: its server and name, from what Windows says a drive letter stands for, such as
/// `\Device\LanmanRedirector\;Z:00000000000a1b2c\server\share`. The number in it is another one after each sign-in.
pub(crate) fn share_id(device: &str) -> u64 {
    let rest = device.find(';').map_or(device, |at| &device[at..]);
    let share = rest.find('\\').map_or(rest, |at| &rest[at..]);
    digest(&fold_text(share.as_bytes()), 0) & 0xFFFF_FFFF
}

/// Whether the top folder of a drive can be opened at this moment.
pub fn reachable(label: &str) -> bool {
    open(format!("{label}\\").as_bytes(), FILE_LIST_DIRECTORY, SHARE_ALL, BACKUP).is_ok()
}

/// Describes a drive such as `C:`; optical drives give nothing.
pub fn volume(label: &str) -> Option<Volume> {
    let label = label.to_string();
    match drive_type(&label) {
        DRIVE_REMOTE => {
            let serial = share_id(&device_of(&label)?);
            Some(Volume { label, fs: NETWORK.into(), serial, ntfs: false, live: false, net: true })
        }
        DRIVE_FIXED | DRIVE_REMOVABLE => {
            let (serial, fs) = volume_info(&label)?;
            let ntfs = fs == "NTFS";
            let live = ntfs && position(&label).is_some();
            Some(Volume { label, fs, serial: serial.into(), ntfs, live, net: false })
        }
        _ => None,
    }
}

/// Whether a label is a drive letter. One from a file could be anything, and `\\.\UNC\server\share` leads to a server.
pub(crate) fn is_drive(label: &str) -> bool {
    matches!(label.as_bytes(), [c, b':'] if c.is_ascii_alphabetic())
}

/// Whether a path is on another computer.
pub fn is_far(path: &str) -> bool {
    path.starts_with(r"\\") || path.get(..2).is_some_and(|drive| drive_type(drive) == DRIVE_REMOTE)
}

/// The drive letters that stand for a folder on another computer, as bits. Asks no server.
pub fn far_letters() -> u32 {
    letters(u32::MAX).enumerate().filter(|(_, label)| drive_type(label) == DRIVE_REMOTE).fold(0, |bits, (i, _)| bits | 1 << i)
}
