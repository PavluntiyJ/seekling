//! Which file systems are mounted where, and which of them a scan goes into.

use std::{fs, io};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mount {
    pub at: Vec<u8>,
    pub fs: String,
}

/// File systems on a disk of this computer. A scan leaves the others alone unless it was started inside one: `/proc` and `/sys`
/// hold no files, a server that is away can block for minutes, and an overlay shows files that are elsewhere too.
const LOCAL: [&str; 17] = [
    "btrfs", "ext2", "ext3", "ext4", "xfs", "f2fs", "bcachefs", "zfs", "jfs", "reiserfs", "nilfs2", "vfat", "exfat", "ntfs", "ntfs3",
    "fuseblk", "hfsplus",
];

impl Mount {
    pub fn local(&self) -> bool {
        LOCAL.contains(&&self.fs[..])
    }
}

/// The kernel writes a space, tab, newline or backslash in a path as `\` and three octal digits.
fn unescape(mut t: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(t.len());
    loop {
        match *t {
            [b'\\', x @ b'0'..=b'3', y @ b'0'..=b'7', z @ b'0'..=b'7', ..] => {
                out.push((x - b'0') * 64 + (y - b'0') * 8 + (z - b'0'));
                t = &t[4..];
            }
            [c, ..] => {
                out.push(c);
                t = &t[1..];
            }
            [] => return out,
        }
    }
}

/// Reads the text of `/proc/self/mountinfo`. Of several mounts in one place the last one counts, since it covers the others.
pub fn parse_mounts(text: &[u8]) -> Vec<Mount> {
    let mut out: Vec<Mount> = Vec::new();
    for line in text.split(|&c| c == b'\n') {
        let words: Vec<&[u8]> = line.split(|&c| c == b' ').collect();
        // The number of optional fields before the dash varies.
        let Some(dash) = words.iter().skip(6).position(|w| *w == b"-") else { continue };
        let Some(fs) = words.get(6 + dash + 1) else { continue };
        let at = unescape(words[4]);
        out.retain(|m| m.at != at);
        out.push(Mount { at, fs: String::from_utf8_lossy(fs).into_owned() });
    }
    out
}

pub fn mounts() -> io::Result<Vec<Mount>> {
    Ok(parse_mounts(&fs::read("/proc/self/mountinfo")?))
}
