//! Reads the MFT of a volume, which is faster than a scan and needs an elevated process.

use crate::journal::position;
use crate::volume::{Volume, is_drive};
use crate::win32::*;
use crate::{u32_at, u64_at};
use seekling_engine::ntfs::{MAX_CLUSTERS, Mft, mft_runs};
use seekling_engine::{Builder, Index};
use std::fs::File;
use std::os::windows::fs::FileExt;
use windows_sys::Win32::Foundation::GENERIC_READ;
use windows_sys::Win32::System::Ioctl::FSCTL_GET_NTFS_VOLUME_DATA;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MftError {
    Denied,
    NotNtfs,
    /// The MFT is in too many pieces. Scan instead.
    Fragmented,
    Io,
}

/// Reads the whole MFT. Needs an elevated process.
pub fn build_from_mft(v: &Volume) -> Result<Index, MftError> {
    // Behind `\\.\` another name could be anything.
    if !is_drive(&v.label) {
        return Err(MftError::NotNtfs);
    }
    let start = position(&v.label);
    let h = open_drive(&v.label, GENERIC_READ, 0).map_err(|_| MftError::Denied)?;
    let mut ix = read_mft(&h, &v.label)?.finish();
    ix.serial = v.serial;
    if let Some(j) = start {
        ix.journal = j.id;
        ix.next_usn = j.next;
    }
    Ok(ix)
}

/// Fills `b` from this place, or fails. A server may bring less at a time than it was asked for.
pub(crate) fn read_at(h: &File, mut at: u64, mut b: &mut [u8]) -> Option<()> {
    while !b.is_empty() {
        let got = h.seek_read(b, at).ok().filter(|&n| n > 0)?;
        at += got as u64;
        b = &mut b[got..];
    }
    Some(())
}

fn read_mft(h: &File, label: &str) -> Result<Builder, MftError> {
    let mut b = Block::<96>::new();
    // The last field read ends at byte 72.
    let Ok(72..) = ioctl(h, FSCTL_GET_NTFS_VOLUME_DATA, &[], &mut b) else { return Err(MftError::NotNtfs) };
    let cluster = u64::from(u32_at(&b.0, 44));
    let rec = u64::from(u32_at(&b.0, 48));
    let valid = u64_at(&b.0, 56);
    let start = u64_at(&b.0, 64);
    let sizes = (512..=65_536).contains(&rec) && rec.is_power_of_two() && (512..=2_097_152).contains(&cluster) && cluster % 512 == 0;
    if !sizes || start > MAX_CLUSTERS {
        return Err(MftError::NotNtfs);
    }
    let mut first = vec![0; cluster.max(rec) as usize];
    read_at(h, start * cluster, &mut first).ok_or(MftError::Io)?;
    let runs = mft_runs(&mut first[..rec as usize]).ok_or(MftError::NotNtfs)?;
    let mut total = 0;
    for (_, clusters) in &runs {
        total += clusters * cluster;
        if total > 0x4000_0000_0000_0000 {
            return Err(MftError::NotNtfs);
        }
    }
    // A badly fragmented MFT keeps the rest of its map in other records.
    if total < valid || (cluster < rec && rec % cluster != 0) {
        return Err(MftError::Fragmented);
    }
    let mut mft = Mft::new();
    let mut b = vec![0; 4_194_304];
    let mut n = 0;
    for (at, clusters) in runs {
        let (mut at, mut left) = (at * cluster, clusters * cluster);
        if left % rec != 0 {
            return Err(MftError::Fragmented);
        }
        while left > 0 && u64::from(n) * rec < valid {
            let len = left.min(b.len() as u64);
            let part = &mut b[..len as usize];
            read_at(h, at, part).ok_or(MftError::Io)?;
            for r in part.chunks_exact_mut(rec as usize) {
                if u64::from(n) * rec >= valid || n == u32::MAX {
                    break;
                }
                mft.add(n, r, label);
                n += 1;
            }
            at += len;
            left -= len;
        }
    }
    Ok(mft.finish())
}
