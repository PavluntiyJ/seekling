//! What Seekling asks of Linux: mounts, folder listings, inotify and what is in files, and the server behind the Qt window. It is
//! a port of `src/linux`, which is written in Blood.
#![cfg(target_os = "linux")]

mod find;
mod follow;
mod kernel;
mod mounts;
mod probe;
mod scan;
mod serve;
mod time;
mod whole;

#[cfg(test)]
mod tests;

pub use find::find;
pub use kernel::zone_offset;
pub use mounts::{Mount, mounts};
pub use probe::{MAX_READ, Probe};
pub use scan::{Rules, path_of, real_path, scan};
pub use serve::serve;
pub use time::parse;
pub use whole::write_whole;

use std::ffi::OsStr;
use std::os::unix::ffi::OsStrExt;
use std::path::Path;

/// A path as the system has it, which need not be text.
fn as_path(path: &[u8]) -> &Path {
    Path::new(OsStr::from_bytes(path))
}
