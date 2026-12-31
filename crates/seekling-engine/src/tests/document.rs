use super::*;
use crate::flate::crc32;
use miniz_oxide::deflate::compress_to_vec;

/// A ZIP archive with these parts, packed the usual way.
fn zipped(parts: &[(&str, &str)]) -> Vec<u8> {
    let (mut out, mut dir) = (Vec::new(), Vec::new());
    for (name, text) in parts {
        let at = out.len() as u32;
        let data = compress_to_vec(text.as_bytes(), 6);
        let mut same: Vec<u8> = [0u16, 8, 0, 0].iter().flat_map(|v| v.to_le_bytes()).collect();
        same.extend([crc32(text.as_bytes()), data.len() as u32, text.len() as u32].iter().flat_map(|v| v.to_le_bytes()));
        same.extend((name.len() as u16).to_le_bytes());
        // The two lists may say different things about the extra field.
        out.extend([&b"PK\x03\x04\x14\0"[..], &same, &[3, 0], name.as_bytes(), &[0; 3], &data].concat());
        dir.extend([&b"PK\x01\x02\x14\0\x14\0"[..], &same, &[0; 12], &at.to_le_bytes(), name.as_bytes()].concat());
    }
    let (at, n) = (out.len() as u32, (parts.len() as u16).to_le_bytes());
    out.extend_from_slice(&dir);
    out.extend([&b"PK\x05\x06\0\0\0\0"[..], &n, &n, &(dir.len() as u32).to_le_bytes(), &at.to_le_bytes(), &[0, 0]].concat());
    out
}

/// The text of every part, as a search sees it, or why there is none.
fn read_document(b: &[u8]) -> String {
    let n = b.len();
    let Some((at, len)) = directory(&b[n.saturating_sub(ZIP_TAIL)..], n) else { return "no directory".into() };
    let Some(parts) = text_parts(&b[at..at + len], n) else { return "bad parts".into() };
    let mut out = Vec::new();
    for p in parts {
        if p.at + 30 > n {
            return "outside".into();
        }
        let Some(d) = part_data(p, &b[p.at..p.at + 30], n) else { return "bad header".into() };
        let Some(t) = part_text(p, b[d..d + p.packed].to_vec()) else { return "bad data".into() };
        out.push(String::from_utf8_lossy(&t).into_owned());
    }
    out.join("|")
}

#[test]
fn documents_are_known_by_their_extension() {
    for good in ["a.docx", r"C:\x\B.XLSX", ".odt", "a.b.epub"] {
        assert!(is_document(good.as_bytes()), "{good}");
    }
    for bad in ["docx", "a.doc", "a.docx.txt", "", ".", "a.", "a.zip", "a.docxx"] {
        assert!(!is_document(bad.as_bytes()), "{bad}");
    }
}

#[test]
fn the_text_of_xml_is_what_a_reader_sees() {
    for (xml, want) in [
        ("<w:p><w:r><w:t>Hel</w:t></w:r><w:r><w:t>lo you</w:t></w:r></w:p><w:p>next</w:p>", "\nHello you\nnext\n"),
        ("a<w:tab/>b<w:br/>c<text:s/>d<text:line-break/>e", "a b\nc d\ne"),
        ("a &amp;&lt;b&gt; &#1055;&#x44F; &#x1F600;&#160;x&nbsp;y", "a &<b> Пя 😀 x y"),
        ("&bogus; &#; &#xZ; &#x110000; &#xD800; &", "&bogus; &#; &#xZ; &#x110000; &#xD800; &"),
        ("two\r\n    words\u{A0}here", "two words here"),
        ("<a title=\"x > y\">z</a><!-- <p>no</p> -->!", "z!"),
        ("<![CDATA[1 < 2]]>", "1 < 2"),
        ("<![CDATA[open", "open"),
        ("<!-- open", ""),
        ("a<b", "a"),
        ("<", ""),
        ("", ""),
        ("<![CDATA[]]>", ""),
        ("<style>p {}</style>t<script a='b'>if (a<b) {}</script>u", "tu"),
        ("<row><c r=\"A1\" t=\"s\"><v>17</v></c><c r=\"B1\"><v>42</v></c></row>", "\n42\n"),
        ("<si><t>One</t></si><si><t>Two</t></si>", "\nOne\nTwo\n"),
    ] {
        assert_eq!(String::from_utf8_lossy(&plain_text(xml.into())), want, "{xml}");
    }
}

#[test]
fn a_document_gives_the_text_of_its_parts() {
    let b = zipped(&[
        ("[Content_Types].xml", "<x>types</x>"),
        ("word/document.xml", "<w:t>body</w:t>"),
        ("docProps/app.xml", "<a>Program</a>"),
        ("word/media/a.png", "png"),
        ("docProps/core.xml", "<t>me</t>"),
    ]);
    assert_eq!(read_document(&b), "body|me");
    // Something behind the archive's own end, as a comment.
    let mut more = b.clone();
    more[b.len() - 2] = 4;
    more.extend([1, 2, 3, 4]);
    assert_eq!(read_document(&more), "body|me");
    assert_eq!(read_document(&zipped(&[])), "");
    assert_eq!(read_document(&b[..b.len() - 1]), "no directory");
    assert_eq!(read_document(b""), "no directory");
}

/// A list of `n` parts named `a.xml`.
fn part_list(n: usize, size: u32, packed: u32) -> Vec<u8> {
    let mut d = vec![0; 46];
    for (at, v) in [(0, 0x0201_4b50u32), (20, packed), (24, size)] {
        d[at..at + 4].copy_from_slice(&v.to_le_bytes());
    }
    d[10] = 8;
    d[28] = 5;
    d.extend(b"a.xml");
    // One after the other in the file.
    let mut all = d.repeat(n);
    for k in 0..n {
        all[k * 51 + 42..k * 51 + 46].copy_from_slice(&(k as u32 * (30 + packed)).to_le_bytes());
    }
    all
}

#[test]
fn a_small_file_cant_claim_to_hold_endless_text() {
    // Four parts of 128 MB are the most.
    assert_eq!(text_parts(&part_list(4, 134_217_728, 100), 9000).unwrap().len(), 4);
    assert!(text_parts(&part_list(5, 134_217_728, 100), 9000).is_none());
    assert!(text_parts(&part_list(2, 10, 970), 2000).is_some() && text_parts(&part_list(3, 10, 970), 2000).is_none());
}

#[test]
fn no_two_parts_can_be_the_same_bytes_of_the_file() {
    let places = |at: &[u32]| {
        let mut d = part_list(at.len(), 10, 970);
        for (k, at) in at.iter().enumerate() {
            d[k * 51 + 42..k * 51 + 46].copy_from_slice(&at.to_le_bytes());
        }
        text_parts(&d, 1_000_000).is_some()
    };
    assert!(places(&[]) && places(&[0, 1000, 2000]) && places(&[5000, 0, 1000]));
    assert!(!places(&[0, 0]) && !places(&[0, 999]) && !places(&[5000, 0, 5999]));
}

#[test]
fn a_part_of_very_many_empty_blocks_is_refused() {
    let part = |blocks: usize| {
        let mut data = [0, 0, 0, 0xFF, 0xFF].repeat(blocks - 1);
        data.extend([1, 0, 0, 0xFF, 0xFF]);
        let p = text_parts(&part_list(1, 0, data.len() as u32), 9_000_000).unwrap()[0];
        part_text(p, data).is_some()
    };
    assert!(part(200_000) && !part(200_001));
}

#[test]
fn a_part_that_is_not_packed_is_read_too() {
    let mut list = part_list(1, 8, 8);
    list[10] = 0;
    list[16..20].copy_from_slice(&crc32(b"<p>hi</p").to_le_bytes());
    let p = text_parts(&list, 9000).unwrap()[0];
    assert_eq!(part_text(p, b"<p>hi</p".to_vec()), Some(b"\nhi\n".to_vec()));
}

#[test]
fn a_damaged_document_is_refused_never_read_out_of_bounds() {
    let good =
        zipped(&[("word/document.xml", "<w:t>some text that is long enough to be packed, packed, packed</w:t>"), ("a.xml", "<p>b</p>")]);
    let want = read_document(&good);
    assert!(want.len() > 60);
    // Each byte in turn, with values that make offsets and sizes huge or small.
    for i in 0..good.len() {
        for v in [0, 1, 0x7F, 0xFF] {
            let mut b = good.clone();
            b[i] = v;
            let got = read_document(&b);
            // A change in text itself can't get past the checksum.
            assert!(!got.contains("packed") || got.starts_with(&want[..20]), "{v} at {i}: {got}");
        }
        assert_ne!(read_document(&good[..i]), want);
    }
    // The checksum in the list doesn't fit the text.
    let mut wrong = good.clone();
    let (at, _) = directory(&good, good.len()).unwrap();
    wrong[at + 16] ^= 1;
    assert_eq!(read_document(&wrong), "bad data");
}

#[test]
fn a_code_page_is_one_more_way_to_write_the_text() {
    let mut n = Needle::new("Да".as_bytes());
    assert!(!n.found(&[0xC4, 0xE0]));
    n.also(vec![(vec![0xE4], vec![0xC4]), (vec![0xE0], vec![0xC0])]);
    n.also(vec![]);
    assert!(n.found(&[1, 0xC4, 0xE0]) && n.found(&[0xE4, 0xC0]) && !n.found(&[0xE4, 0xE4]) && n.found("дА".as_bytes()));
}

#[test]
fn an_encrypted_or_oversized_part_or_list_of_parts_is_refused() {
    let mut locked = part_list(1, 10, 100);
    assert!(text_parts(&locked, 9000).is_some());
    locked[8] = 1;
    assert!(text_parts(&locked, 9000).is_none());
    // The file is large enough to hold it, so only the limit on a packed part can say no.
    assert!(text_parts(&part_list(1, 10, 33_554_432), 100_000_000).is_some());
    assert!(text_parts(&part_list(1, 10, 33_554_433), 100_000_000).is_none());
    // The record at the end of an archive, naming a list of this length at the start.
    for (len, ok) in [(8_388_608u32, true), (8_388_609, false)] {
        let tail = [&b"PK\x05\x06"[..], &[0; 8], &len.to_le_bytes(), &[0; 6]].concat();
        assert_eq!(directory(&tail, 20_000_000).is_some(), ok);
    }
}

#[test]
fn the_files_that_only_describe_an_archive_are_not_its_text() {
    let b = zipped(&[("META-INF/container.xml", "<x>container</x>"), ("a.xml", "<p>body</p>")]);
    assert_eq!(read_document(&b), "\nbody\n");
}

/// Whole archives, for `write_questions`.
pub(super) fn samples() -> Vec<Vec<u8>> {
    let long = "<w:p><w:r><w:t>Some text &amp; more</w:t></w:r></w:p>".repeat(200);
    vec![
        zipped(&[]),
        zipped(&[("[Content_Types].xml", "<x>types</x>"), ("word/document.xml", "<w:t>body</w:t>"), ("docProps/core.xml", "<t>me</t>")]),
        zipped(&[("word/document.xml", &long), ("word/media/a.png", "png"), ("a.xml", "")]),
        zipped(&[
            ("content.xml", "<text:p>odt</text:p>"),
            ("OEBPS/a.xhtml", "<p>x</p>"),
            ("b.html", "<p>y</p>"),
            ("META-INF/container.xml", "<x/>"),
        ]),
    ]
}

#[test]
fn parts_that_are_not_packed_are_read_as_they_are() {
    let text = "<w:t>as it is</w:t>";
    let mut b = zipped(&[("a.xml", text)]);
    let packed = compress_to_vec(text.as_bytes(), 6).len();
    // The archive again, with the text itself and the method for that, in both lists.
    let dir = b.windows(4).position(|w| w == b"PK\x01\x02").unwrap();
    let start = dir - packed;
    b.splice(start..dir, text.bytes());
    let dir = start + text.len();
    let len = (text.len() as u32).to_le_bytes();
    (b[8], b[dir + 10]) = (0, 0);
    b[18..22].copy_from_slice(&len);
    b[dir + 20..dir + 24].copy_from_slice(&len);
    let end = b.len() - 22;
    b[end + 16..end + 20].copy_from_slice(&(dir as u32).to_le_bytes());
    assert_eq!(read_document(&b), "as it is");
}
