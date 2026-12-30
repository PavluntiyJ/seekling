//! What Seekling asks of Windows: volumes, folder listings, the change journal, the MFT and what is in files. It is a port of
//! `src/native`, which is written in Blood.
#![cfg(windows)]

mod journal;
mod mft;
mod probe;
mod scan;
mod time;
mod volume;
mod watch;
mod whole;
mod win32;

#[cfg(test)]
mod tests;

pub use journal::{Changes, Journal, catch_up, changes, continues, journal, look, open_journal};
pub use mft::{MftError, build_from_mft};
pub use probe::{MAX_READ, Probe, may_ask};
pub use scan::{build, scan};
pub use time::{local_time, parse, utc_offset};
pub use volume::{NETWORK, Volume, far_letters, is_far, reachable, volume, volumes};
pub use watch::{Eye, Seen, facts, file_stamp, file_times, stays, wait_for, watch};
pub use whole::write_whole;
pub use win32::{drives, harden, memory, until_zero, wide, wide_path, with_mapped};

/// The numbers in what Windows hands out. All panic outside of `b`.
fn u32_at(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(*b[at..].first_chunk().expect("four bytes"))
}
fn u64_at(b: &[u8], at: usize) -> u64 {
    u64::from_le_bytes(*b[at..].first_chunk().expect("eight bytes"))
}
