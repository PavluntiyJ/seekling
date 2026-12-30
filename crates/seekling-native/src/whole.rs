//! Whole files of the program's own.

use std::fs::{self, File};
use std::io::{Result, Write};
use std::path::{Path, PathBuf};

/// Writes a file under another name first, so that nobody finds half of it and the old one stays if this fails.
pub fn write_whole(path: &str, data: &[u8]) -> Result<()> {
    let mut part = PathBuf::from(path).into_os_string();
    part.push(format!(".{}.tmp", std::process::id()));
    let part = Path::new(&part);
    let mut f = File::create_new(part)?;
    let done = f.write_all(data).and_then(|()| f.sync_all());
    drop(f);
    done.and_then(|()| fs::rename(part, path)).inspect_err(|_| {
        let _ = fs::remove_file(part);
    })
}
