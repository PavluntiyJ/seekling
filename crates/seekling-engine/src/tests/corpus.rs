//! Writes the samples that fuzzing starts from. `fuzz/README.md` says how.

use super::*;
use std::fs;
use std::path::Path;

#[test]
#[ignore = "writes files for fuzzing"]
fn write_corpus() {
    let dir = std::env::var("SEEKLING_CORPUS").expect("SEEKLING_CORPUS is the folder to write to");
    let put = |target: &str, samples: Vec<Vec<u8>>| {
        let dir = Path::new(&dir).join(target);
        fs::create_dir_all(&dir).unwrap();
        for (i, sample) in samples.iter().enumerate() {
            fs::write(dir.join(format!("sample-{i:03}")), sample).unwrap();
        }
    };
    put("index", [1, 2, 9, 40, 300].map(|rows| crate::save(&crate::bench::synthetic(rows))).to_vec());
    put("pdf", crate::pdf::tests::samples());
    put("zip", document::samples());
    put("efu", filelist::samples());
    put("release", [r#"{"id":1,"tag_name":"v0.3.0","name":"x"}"#, r#"{ "tag_name" : "0.2.10" }"#].map(|t| t.as_bytes().to_vec()).to_vec());
    let records: Vec<u8> = ntfs::record_samples().into_iter().flat_map(|(rec, r)| [&rec.to_le_bytes()[..], &r].concat()).collect();
    let kind = |k: u8, d: &[u8]| [&[k], d].concat();
    let runs = [0x21, 0x18, 0x34, 0x56, 0x11, 0x10, 0xF0, 0];
    put("ntfs", vec![kind(0, &ntfs::journal_sample()), kind(1, &follow::report_sample()), kind(2, &runs), kind(3, &records)]);
}
