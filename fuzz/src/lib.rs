//! What each target does with its bytes. Whatever they are, nothing here may panic, hang or take much memory.

use seekling_engine::ntfs::{Mft, mft_runs, runs, touched, usn_records};
use seekling_engine::*;
use std::sync::atomic::AtomicU64;

/// A name, and what it does with the bytes.
type Target = (&'static str, fn(&[u8]));

pub const TARGETS: [Target; 6] = [("index", index), ("pdf", pdf), ("zip", zip), ("efu", efu), ("ntfs", ntfs), ("release", release)];

/// An index file. Its checksum is put right first, because no fuzzer would find one and anybody can compute it.
pub fn index(data: &[u8]) {
    let mut file = data.to_vec();
    if file.len() >= 64 {
        let sum = digest(&file[64..], digest(&file[..56], 0));
        file[56..64].copy_from_slice(&sum.to_le_bytes());
    }
    let Ok(ix) = load(&file) else { return };
    assert!(save(&ix) == file, "an index is saved as it was loaded");
    let stamp = AtomicU64::new(1);
    for text in ["a", "path:a\\b", "ext:a;b", "regex:a.*b", "infolder:a", "!empty: size:>1 | dm:2020"] {
        let Ok(q) = parse(text, Now { unix: 1_700_000_000, offset: 0 }) else { continue };
        let bits = find_bits(&ix, &q, &stamp, 1);
        let rows = pick(&bits, &ix, count_bits(&bits), &stamp, 1);
        for by in [SortBy::Path, SortBy::Size, SortBy::Date] {
            assert_eq!(order_by(&ix, &rows, by).len(), rows.len());
        }
        let mut path = Vec::new();
        for &r in rows.iter().take(100) {
            path.clear();
            ix.path_into(r as usize, &mut path);
        }
    }
}

pub fn pdf(data: &[u8]) {
    let _ = pdf_text(data, || false);
}

/// A document in a ZIP archive, read the way the program does.
pub fn zip(data: &[u8]) {
    let size = data.len();
    let tail = &data[size.saturating_sub(65_557)..];
    let Some((at, len)) = directory(tail, size) else { return };
    let dir = data.get(at..at + len).expect("the list of parts lies in the file");
    for p in text_parts(dir, size).unwrap_or_default() {
        let Some(from) = data.get(p.at..p.at + 30).and_then(|header| part_data(p, header, size)) else { continue };
        let packed = data.get(from..from + p.packed).expect("a part lies in the file");
        let _ = part_text(p, packed.to_vec());
    }
}

pub fn efu(data: &[u8]) {
    for (_, ix) in read_efu(data, "C:\\lists").unwrap_or_default() {
        assert!(load(&save(&ix)).is_ok(), "an index made of a list can be saved and loaded");
    }
}

/// What GitHub says about the newest release.
pub fn release(data: &[u8]) {
    let _ = newer_release(data, "0.2.1");
}

/// The first byte says what the rest is: journal records, reports about a folder, cluster runs or file records.
pub fn ntfs(data: &[u8]) {
    let Some((kind, data)) = data.split_first() else { return };
    match kind % 4 {
        0 => {
            let _ = touched(&usn_records(data).0);
        }
        1 => {
            let _ = trace(&reported(data));
        }
        2 => {
            let _ = runs(data);
        }
        _ => {
            let mut mft = Mft::new();
            // The number of a record and the record.
            for piece in data.chunks(4 + 1024) {
                let Some((rec, r)) = piece.split_first_chunk() else { break };
                let mut r = r.to_vec();
                let _ = mft_runs(&mut r.clone());
                mft.add(u32::from_le_bytes(*rec), &mut r, "C:");
            }
            let ix = mft.finish().finish();
            assert!(load(&save(&ix)).is_ok(), "an index made of file records can be saved and loaded");
        }
    }
}
