//! Puts the version, the manifest and the icon into a program. The build scripts of both programs include this file. The linker takes
//! them as a `.res` file, which is only a row of records, so no resource compiler is needed.

use std::path::Path;
use std::{env, fs};

const ICON: u16 = 3;
const ICON_GROUP: u16 = 14;
const VERSION: u16 = 16;
const MANIFEST: u16 = 24;

/// A file from the top folder of the repository. The program is built again when it changes.
fn read(name: &str) -> Vec<u8> {
    let path = Path::new("../..").join(name);
    println!("cargo::rerun-if-changed={}", path.display());
    fs::read(&path).unwrap_or_else(|e| panic!("{name}: {e}"))
}

pub fn embed(exe: &str, description: &str, manifest: &str, icon: Option<&str>) {
    let version = String::from_utf8(read("VERSION")).expect("VERSION").trim().to_owned();
    println!("cargo::rustc-env=SEEKLING_VERSION={version}");
    println!("cargo::rerun-if-changed=../../res/resources.rs");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let mut res = Vec::new();
    // An empty record comes first.
    record(&mut res, 0, 0, 0, &[]);
    if let Some(icon) = icon {
        icons(&mut res, &read(icon));
    }
    record(&mut res, MANIFEST, 1, 1033, &read(manifest));
    record(&mut res, VERSION, 1, 1033, &version_info(&version, exe, description));
    let out = Path::new(&env::var("OUT_DIR").expect("OUT_DIR")).join("program.res");
    fs::write(&out, res).expect("program.res");
    println!("cargo::rustc-link-arg={}", out.display());
    // Windows looks for every DLL the program needs in System32 only. Otherwise one dropped beside it, say in Downloads, would run
    // instead of Windows' own.
    println!("cargo::rustc-link-arg=/DEPENDENTLOADFLAG:0x800");
}

fn u16s(b: &mut Vec<u8>, all: &[u16]) {
    b.extend(all.iter().flat_map(|n| n.to_le_bytes()));
}

fn u32s(b: &mut Vec<u8>, all: &[u32]) {
    b.extend(all.iter().flat_map(|n| n.to_le_bytes()));
}

fn pad(b: &mut Vec<u8>) {
    b.resize(b.len().next_multiple_of(4), 0);
}

fn record(res: &mut Vec<u8>, kind: u16, name: u16, language: u16, data: &[u8]) {
    u32s(res, &[data.len() as u32, 32]);
    // Kind and name as numbers, the version of the data, and flags: movable, pure.
    u16s(res, &[0xFFFF, kind, 0xFFFF, name, 0, 0, 0x30, language]);
    u32s(res, &[0, 0]);
    res.extend(data);
    pad(res);
}

/// Every size of the icon on its own, and the list of them, which has the number the program asks for.
fn icons(res: &mut Vec<u8>, ico: &[u8]) {
    let count = u16::from_le_bytes([ico[4], ico[5]]);
    let mut group = ico[..6].to_vec();
    for i in 0..count {
        let entry = &ico[6 + 16 * usize::from(i)..][..16];
        let number = |at: usize| u32::from_le_bytes(entry[at..at + 4].try_into().expect("four bytes")) as usize;
        record(res, ICON, i + 1, 1033, &ico[number(12)..][..number(8)]);
        group.extend(&entry[..12]);
        u16s(&mut group, &[i + 1]);
    }
    record(res, ICON_GROUP, 1, 1033, &group);
}

/// A block of the version record: its length, that of its value, whether that is text, a name, the value and what is in it.
fn block(name: &str, words: usize, text: bool, value: &[u8], inside: &[Vec<u8>]) -> Vec<u8> {
    let mut b = Vec::new();
    u16s(&mut b, &[0, words as u16, text.into()]);
    u16s(&mut b, &name.encode_utf16().chain([0]).collect::<Vec<_>>());
    pad(&mut b);
    b.extend(value);
    for x in inside {
        pad(&mut b);
        b.extend(x);
    }
    let len = b.len() as u16;
    b[..2].copy_from_slice(&len.to_le_bytes());
    b
}

fn version_info(version: &str, exe: &str, description: &str) -> Vec<u8> {
    let mut n = version.split('.').map(|p| p.parse::<u32>().expect("a number"));
    let mut next = || n.next().expect("three numbers");
    let (high, low) = (next() << 16 | next(), next() << 16);
    let mut fixed = Vec::new();
    // The signature, the version of this record, file and product, no flags out of 0x3F, Windows NT, and a program.
    u32s(&mut fixed, &[0xFEEF_04BD, 0x1_0000, high, low, high, low, 0x3F, 0, 0x4_0004, 1, 0, 0, 0]);
    let string = |name: &str, value: &str| {
        let mut b = Vec::new();
        u16s(&mut b, &value.encode_utf16().chain([0]).collect::<Vec<_>>());
        block(name, b.len() / 2, true, &b, &[])
    };
    let strings = [
        string("FileDescription", description),
        string("FileVersion", version),
        string("InternalName", exe.trim_end_matches(".exe")),
        string("LegalCopyright", "Copyright (c) 2026 PavluntiyJ. MIT License."),
        string("OriginalFilename", exe),
        string("ProductName", "Seekling"),
        string("ProductVersion", version),
    ];
    // English of the United States, in Unicode.
    let table = block("StringFileInfo", 0, true, &[], &[block("040904B0", 0, true, &[], &strings)]);
    let translation = block("VarFileInfo", 0, true, &[], &[block("Translation", 4, false, &[9, 4, 0xB0, 4], &[])]);
    block("VS_VERSION_INFO", fixed.len(), false, &fixed, &[table, translation])
}
