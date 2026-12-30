use super::*;
use crate::ntfs::*;

fn wide(s: &str) -> Vec<u8> {
    s.encode_utf16().flat_map(u16::to_le_bytes).collect()
}

fn usn(major: u16, rec: u64, parent: u64, reason: u32, attrs: u32, name: &str) -> Vec<u8> {
    let name = wide(name);
    let head = if major == 3 { 76 } else { 60 };
    let len = (head + name.len()).next_multiple_of(8);
    // Version 3 has numbers of 16 bytes for files.
    let id = |n: u64| if major == 3 { u128::from(n).to_le_bytes().to_vec() } else { n.to_le_bytes().to_vec() };
    let mut b = [&(len as u32).to_le_bytes()[..], &major.to_le_bytes(), &[0; 2], &id(rec | 1 << 48), &id(parent), &[0; 16]].concat();
    b.extend([reason, 0, 0, attrs].iter().flat_map(|v| v.to_le_bytes()));
    b.extend([name.len() as u16, head as u16].iter().flat_map(|v| v.to_le_bytes()));
    b.extend(name);
    b.resize(len, 0);
    b
}

fn buffer(recs: &[Vec<u8>]) -> Vec<u8> {
    [vec![0; 8], recs.concat()].concat()
}

#[test]
fn journal_records_of_both_versions() {
    let (r, bad) = usn_records(&buffer(&[usn(2, 40, 5, 0x100, 0x20, "a.txt"), usn(3, 41, 40, R_DELETE, 0x10, "Übung 日本")]));
    assert!(bad == 0 && r.len() == 2);
    assert_eq!((r[1].rec, r[1].parent, r[1].seq), (41, 40, 1));
}

#[test]
fn malformed_journal_records_are_counted_and_skipped() {
    let ok = || usn(2, 42, 5, 0x100, 0, "ok");
    let mut odd = usn(2, 40, 5, 0x100, 0, "a.txt");
    odd[14] = 9;
    odd[12] = 1;
    let (r, bad) = usn_records(&buffer(&[odd, usn(9, 1, 1, 0, 0, "v9"), ok()]));
    assert_eq!((r.len(), bad), (1, 2));
    let mut short = usn(2, 40, 5, 0x100, 0, "a.txt");
    short[0] = 0;
    let (none, stop) = usn_records(&buffer(&[short, ok()]));
    assert_eq!((none.len(), stop), (0, 1));
}

#[test]
fn no_byte_string_can_crash_the_journal_decoder() {
    many(|_, t| {
        let mut b = buffer(&[usn(2, 40, 5, 0x100, 0x20, "a.txt"), usn(3, 41, 40, R_DELETE, 0x10, "bcd")]);
        for _ in 0..1 + t.pick(6) {
            let i = t.pick(b.len());
            b[i] = t.byte();
        }
        assert!(usn_records(&b[..t.pick(b.len() + 1)]).0.len() <= 2);
    });
}

#[test]
fn only_the_last_state_of_a_file_matters() {
    let (r, _) = usn_records(&buffer(&[
        usn(2, 30, 5, 0x100, 0x10, "dir"),
        usn(2, 31, 30, R_DELETE, 0x20, "f"),
        usn(2, 30, 40, 0x2000, 0x10, "dir"),
        usn(2, 9, 5, 7, 0x26, "system"),
        usn(2, 60, 11, 0x100, 0x20, "system"),
        usn(2, 31, 30, 0x100, 0x20, "f"),
        usn(2, 32, 30, 0x8000_0200, 0x20, "g"),
    ]));
    let t: Vec<_> = touched(&r).iter().map(|t| (t.rec, t.parent, t.gone)).collect();
    assert_eq!(t, [(30, 40, false), (31, 30, false), (32, 30, true)]);
}

fn put<const N: usize>(d: &mut [u8], at: usize, v: [u8; N]) {
    d[at..at + N].copy_from_slice(&v);
}
fn put16(d: &mut [u8], at: usize, v: u16) {
    put(d, at, v.to_le_bytes());
}
fn put32(d: &mut [u8], at: usize, v: u32) {
    put(d, at, v.to_le_bytes());
}
fn put64(d: &mut [u8], at: usize, v: u64) {
    put(d, at, v.to_le_bytes());
}

fn attr(kind: u32, value: &[u8]) -> Vec<u8> {
    let len = (24 + value.len()).next_multiple_of(8);
    let mut a = vec![0; len];
    put32(&mut a, 0, kind);
    put32(&mut a, 4, len as u32);
    put32(&mut a, 16, value.len() as u32);
    put16(&mut a, 20, 24);
    a[24..24 + value.len()].copy_from_slice(value);
    a
}

fn name_attr(parent: u64, space: u8, name: &str) -> Vec<u8> {
    let name = wide(name);
    let mut v = vec![0; 66];
    put64(&mut v, 0, parent | 3 << 48);
    v[64] = (name.len() / 2) as u8;
    v[65] = space;
    attr(0x30, &[v, name].concat())
}

fn std_attr(attrs: u32) -> Vec<u8> {
    let mut v = [0; 48];
    put64(&mut v, 8, 116_444_736_000_000_000 + 1000 * 10_000_000);
    put32(&mut v, 32, attrs);
    attr(0x10, &v)
}

fn big_data(size: u64) -> Vec<u8> {
    let mut a = vec![0; 72];
    put32(&mut a, 0, 0x80);
    put32(&mut a, 4, 72);
    a[8] = 1;
    put16(&mut a, 32, 64);
    put64(&mut a, 48, size);
    put(&mut a, 64, [0x11, 4, 10]);
    a
}

/// A file record with its sector check in place.
fn record(flags: u16, base: u64, attrs: &[Vec<u8>]) -> Vec<u8> {
    let mut r = vec![0; 1024];
    put32(&mut r, 0, 0x454C_4946);
    put16(&mut r, 4, 48);
    put16(&mut r, 6, 3);
    put16(&mut r, 16, 7);
    put16(&mut r, 20, 56);
    put16(&mut r, 22, flags);
    put64(&mut r, 32, base);
    let all = attrs.concat();
    let end = 56 + all.len();
    r[56..end].copy_from_slice(&all);
    put32(&mut r, end, 0xFFFF_FFFF);
    put32(&mut r, 24, end as u32 + 8);
    r[48] = 0xAB;
    for i in 1..3 {
        r.copy_within(i * 512 - 2..i * 512, 48 + i * 2);
        put(&mut r, i * 512 - 2, [0xAB, 0]);
    }
    r
}

fn feed(m: &mut Mft, rec: u32, mut r: Vec<u8>) {
    m.add(rec, &mut r, "C:");
}

fn root() -> Vec<u8> {
    record(3, 0, &[std_attr(6), name_attr(5, 3, ".")])
}

#[test]
fn file_records_links_extensions_deleted_and_system_files() {
    let mut m = Mft::new();
    feed(&mut m, 0, record(1, 0, &[std_attr(6), name_attr(5, 3, "$MFT")]));
    feed(&mut m, 5, root());
    feed(&mut m, 20, record(3, 0, &[std_attr(0), name_attr(5, 1, "Docs"), name_attr(5, 2, "DOCS~1")]));
    feed(&mut m, 21, record(1, 0, &[std_attr(2), name_attr(20, 3, "big.iso"), big_data(5_000_000_000)]));
    feed(&mut m, 22, record(0, 0, &[std_attr(0), name_attr(20, 3, "deleted")]));
    feed(&mut m, 23, record(1, 0, &[std_attr(0), name_attr(20, 3, "one")]));
    feed(&mut m, 24, record(1, 23, &[name_attr(5, 3, "two"), big_data(1234)]));
    let mut torn = record(1, 0, &[std_attr(0), name_attr(20, 3, "torn")]);
    torn[1022] = 1;
    feed(&mut m, 25, torn);
    assert_eq!(m.bad, 1);
    let ix = m.finish().finish();
    assert_eq!(ix.live(), 5);
    let big = at(&ix, 21);
    assert_eq!((ix.path(big), ix.size[big], ix.mtime[big]), (r"C:\Docs\big.iso".into(), 5_000_000_000, 1000));
    assert!(ix.flags[big] & F_HIDDEN != 0);
    assert_eq!(ix.rows_of(23).iter().map(|&r| ix.size[r as usize]).collect::<Vec<_>>(), [1234, 1234]);
}

#[test]
fn no_byte_string_can_crash_the_file_record_decoder() {
    many(|_, t| {
        let mut r = record(1, 0, &[std_attr(2), name_attr(20, 3, "big.iso"), big_data(5_000_000_000)]);
        for _ in 0..1 + t.pick(8) {
            let i = t.pick(260);
            r[i] = t.byte();
        }
        mft_runs(&mut r.clone());
        let mut m = Mft::new();
        feed(&mut m, 21, r);
        assert!(m.finish().finish().len() <= 1);
    });
}

#[test]
fn cluster_runs_including_backward_ones() {
    assert_eq!(runs(&[0x21, 0x18, 0x34, 0x56, 0x11, 0x05, 0xF0, 0x00]), Some(vec![(0x5634, 0x18), (0x5624, 5)]));
    assert_eq!(runs(&[0x21, 0x18]), None);
    assert_eq!([runs(&[0x11, 0x05, 0x10]), runs(&[])], [None, None]);
    assert_eq!(runs(&[0x11, 0x01, 0x80]), None);
}

#[test]
fn cluster_runs_that_add_up_to_nonsense_are_refused() {
    // Each run moves on by the largest step there is.
    assert_eq!(runs(&[0x71, 0x01, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0x7F].repeat(260)), None);
    assert_eq!(runs(&[0x16, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0x01]), None);
}

fn in_bounds(found: Option<Vec<(u64, u64)>>) -> bool {
    found.unwrap_or_default().iter().all(|r| r.0 <= MAX_CLUSTERS && r.1 <= MAX_CLUSTERS)
}

#[test]
fn no_byte_string_can_crash_the_run_decoder() {
    many(|_, t| {
        let d: Vec<u8> = (0..t.pick(200)).map(|_| t.byte()).collect();
        assert!(in_bounds(runs(&d)));
    });
}

#[test]
fn names_that_are_only_in_extension_records_and_what_hangs_from_system_folders() {
    let mut m = Mft::new();
    feed(&mut m, 5, root());
    feed(&mut m, 51, record(1, 50, &[name_attr(5, 3, "ext only.txt"), big_data(77)]));
    feed(&mut m, 50, record(1, 0, &[std_attr(2)]));
    feed(&mut m, 52, record(1, 0, &[std_attr(0)]));
    feed(&mut m, 27, record(3, 0, &[std_attr(6), name_attr(11, 3, "$RmMetadata")]));
    feed(&mut m, 28, record(3, 0, &[std_attr(6), name_attr(27, 3, "$TxfLog")]));
    let ix = m.finish().finish();
    assert_eq!(ix.live(), 2);
    let i = at(&ix, 50);
    assert_eq!((ix.path(i), ix.size[i], ix.mtime[i], ix.seq[i]), (r"C:\ext only.txt".into(), 77, 1000, 7));
    assert!(ix.flags[i] & F_HIDDEN != 0);
}

#[test]
fn names_no_file_can_have_are_left_out_of_the_mft() {
    let mut m = Mft::new();
    feed(&mut m, 5, root());
    feed(&mut m, 20, record(1, 0, &[std_attr(0), name_attr(5, 3, ".")]));
    feed(&mut m, 21, record(1, 0, &[std_attr(0), name_attr(5, 3, ".."), name_attr(5, 3, "...")]));
    assert_eq!(m.bad, 2);
    let ix = m.finish().finish();
    assert!(ix.live() == 2 && one(&ix, 21) == r"C:\...");
}

#[test]
fn the_mfts_own_record_is_checked_before_it_is_read() {
    let good = record(1, 0, &[big_data(1)]);
    assert_eq!(mft_runs(&mut good.clone()), Some(vec![(10, 4)]));
    // An attribute that ends the record, too short to say where its runs are.
    let mut short = record(1, 0, &[]);
    for (at, v) in [(24, 1024), (56, 0x30), (60, 944), (1000, 0x80), (1004, 24)] {
        put32(&mut short, at, v);
    }
    short[1008] = 1;
    assert_eq!(mft_runs(&mut short), None);
    // A length that no attribute has.
    let mut odd = good.clone();
    put32(&mut odd, 60, 76);
    assert_eq!(mft_runs(&mut odd), None);
    // An attribute that starts inside the header. The sector check's number stands for "not resident".
    let mut early = record(1, 0, &[]);
    put16(&mut early, 20, 40);
    for (at, v) in [(24, 128), (40, 0x80), (44, 80)] {
        put32(&mut early, at, v);
    }
    put16(&mut early, 72, 64);
    put(&mut early, 104, [0x11, 4, 10]);
    assert_eq!(mft_runs(&mut early), None);
}

#[test]
fn no_byte_string_can_crash_the_reader_of_the_mfts_own_record() {
    many(|_, t| {
        // Magic and sector check are right, so that the attributes are read. The last one is near the end.
        let mut r = record(1, 0, &[]);
        let at = 1024 - 8 * (1 + t.pick(14));
        put32(&mut r, 24, if t.flip(4) { t.pick(1100) as u32 } else { 1024 });
        put32(&mut r, 56, 0x30);
        put32(&mut r, 60, (at - 56) as u32);
        for b in &mut r[at..1022] {
            *b = if t.flip(2) { 0 } else { t.byte() };
        }
        put32(&mut r, at, 0x80);
        if at + 8 <= 1022 {
            put32(&mut r, at + 4, if t.flip(2) { 1024 - at } else { t.pick(100) } as u32);
        }
        if at + 10 <= 1022 {
            put(&mut r, at + 8, [1, 0]);
        }
        if at + 34 <= 1022 && t.flip(2) {
            put16(&mut r, at + 32, t.pick(100) as u16);
        }
        assert!(in_bounds(mft_runs(&mut r)));
    });
}

#[test]
fn names_holding_a_zero_are_refused_including_after_non_ascii() {
    let whole = |d: &[u8]| name_utf8(d, 0, d.len());
    assert_eq!(whole(&wide("a\0")), None);
    assert_eq!(whole(&wide("é\0a")), None);
    assert_eq!(whole(&wide("éa")), Some("éa".into()));
}

/// A piece of a journal, for `write_questions`.
pub(super) fn journal_sample() -> Vec<u8> {
    buffer(&[
        usn(2, 30, 5, 0x100, 0x10, "dir"),
        usn(3, 41, 40, R_DELETE, 0x10, "Übung 日本"),
        usn(2, 30, 40, 0x2000, 0x10, "dir"),
        usn(2, 60, 11, 0x100, 0x20, "system"),
        usn(2, 41, 30, 0x8000_0100, 0x20, "f"),
    ])
}

/// File records with their numbers, for `write_questions`.
pub(super) fn record_samples() -> Vec<(u32, Vec<u8>)> {
    vec![
        (0, record(1, 0, &[std_attr(6), name_attr(5, 3, "$MFT"), big_data(1)])),
        (5, root()),
        (20, record(3, 0, &[std_attr(0), name_attr(5, 1, "Docs"), name_attr(5, 2, "DOCS~1")])),
        (21, record(1, 0, &[std_attr(2), name_attr(20, 3, "Größe.iso"), big_data(5_000_000_000)])),
        (23, record(1, 0, &[std_attr(0), name_attr(20, 3, "one")])),
        (24, record(1, 23, &[name_attr(5, 3, "two"), big_data(1234)])),
        (50, record(1, 0, &[std_attr(2)])),
        (51, record(1, 50, &[name_attr(5, 3, "ext only.txt"), attr(0x80, b"small")])),
    ]
}
