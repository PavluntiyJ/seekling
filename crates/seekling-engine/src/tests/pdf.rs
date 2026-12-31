use super::*;
use std::cell::Cell;

/// `plain` as zlib has it, in blocks that are not packed.
fn zlib_stored(plain: &[u8]) -> Vec<u8> {
    let mut out = vec![0x78, 1];
    let mut parts: Vec<&[u8]> = plain.chunks(65_535).collect();
    if parts.is_empty() {
        parts.push(b"");
    }
    for (i, part) in parts.iter().enumerate() {
        let n = part.len() as u16;
        out.push(u8::from(i + 1 == parts.len()));
        out.extend([n.to_le_bytes(), (!n).to_le_bytes()].concat());
        out.extend_from_slice(part);
    }
    let (a, b) = plain.iter().fold((1, 0), |(a, b), &c| ((a + u32::from(c)) % 65_521, (b + a + u32::from(c)) % 65_521));
    out.extend((b << 16 | a).to_be_bytes());
    out
}

fn obj(s: &str) -> Vec<u8> {
    s.into()
}

/// A small PDF with these numbered objects.
fn make_pdf(objs: &[(u32, Vec<u8>)]) -> Vec<u8> {
    let mut out = obj("%PDF-1.4\n");
    for (num, body) in objs {
        out.extend([format!("{num} 0 obj\n").as_bytes(), body, b"\nendobj\n"].concat());
    }
    out.extend(b"trailer\n<< /Root 1 0 R >>\n%%EOF\n");
    out
}

fn stream_obj(more: &str, body: &[u8]) -> Vec<u8> {
    [format!("<< /Length {} {more} >>\nstream\n", body.len()).as_bytes(), body, b"\nendstream"].concat()
}

/// The text of a file. It starts with "part: " if that is not all of it.
fn read_pdf(b: &[u8]) -> String {
    let Some(t) = pdf_text(b, || false) else { return "nothing".into() };
    format!("{}{}", if t.whole { "" } else { "part: " }, lossy(&t.text).trim_ascii())
}

/// A file whose one page has the content stream `content`.
fn simple(content: Vec<u8>) -> Vec<u8> {
    make_pdf(&[
        (1, obj("<< /Type /Catalog /Pages 2 0 R >>")),
        (2, obj("<< /Type /Pages /Kids [3 0 R] /Count 1 >>")),
        (3, obj("<< /Type /Page /Parent 2 0 R /Contents 4 0 R >>")),
        (4, content),
    ])
}

/// A file with one page, whose dictionary has `more` in it. Its content is object 4.
fn one_page(more: &str, content: &str, rest: &[(u32, Vec<u8>)]) -> Vec<u8> {
    let mut all = vec![
        (1, obj("<< /Type /Catalog /Pages 2 0 R >>")),
        (2, obj("<< /Type /Pages /Kids [3 0 R] /Count 1 /Resources << /Font << /F1 5 0 R >> >> >>")),
        (3, obj(&format!("<< /Type /Page /Parent 2 0 R {more} >>"))),
        (4, stream_obj("", content.as_bytes())),
    ];
    all.extend_from_slice(rest);
    make_pdf(&all)
}

#[test]
fn pdf_files_are_known_by_extension() {
    for ok in ["a.pdf", r"C:\docs\REPORT.PDF", ".pdf", "x.y.pdf"] {
        assert!(is_pdf(ok.as_bytes()), "{ok}");
    }
    for no in ["pdf", "a.pdf.txt", "a.pd", "", "a.", "a.docx"] {
        assert!(!is_pdf(no.as_bytes()), "{no}");
    }
}

#[test]
fn a_name_is_cut_however_it_is_written() {
    for piece in ["A", "#41"] {
        let b = format!("/{} 7", piece.repeat(1000)).into_bytes();
        let mut at = 0;
        assert_eq!(read_name(&b, &mut at), Some(vec![b'A'; 128]), "{piece}");
        assert_eq!(&b[at..], b" 7");
    }
}

#[test]
fn plain_and_compressed_pdf_text_is_extracted() {
    let text = r"BT /F1 12 Tf (Hello \(world\)) Tj 0 -14 Td [(foo) -200 (bar) (baz)] TJ (next)' ET";
    let mut pdf = simple(stream_obj("", text.as_bytes()));
    let s = read_pdf(&pdf);
    assert!(s.contains("Hello (world)") && s.contains("foo barbaz") && s.contains("next"));
    // The same without the mark at its start is some other file.
    pdf[1] = b'X';
    assert_eq!(read_pdf(&pdf), "nothing");
    let packed = zlib_stored(b"BT (Compressed text here) Tj ET");
    assert!(read_pdf(&simple(stream_obj("/Filter /FlateDecode", &packed))).contains("Compressed text here"));
}

#[test]
fn pdf_to_unicode_cmap_decodes_cyrillic_text() {
    let cmap = "begincodespacerange
        <0001> <00FF>
        endcodespacerange
        beginbfchar
        <0001> <041F>
        <0002> <0440>
        <0003> <0438>
        <0004> <0432>
        <0005> <0435>
        <0006> <0442>
        endbfchar";
    let pdf = make_pdf(&[
        (1, obj("<< /Type /Catalog /Pages 2 0 R >>")),
        (2, obj("<< /Type /Pages /Kids [3 0 R] /Count 1 >>")),
        (3, obj("<< /Type /Page /Parent 2 0 R /Resources << /Font << /F1 5 0 R >> >> /Contents 4 0 R >>")),
        (4, stream_obj("", b"BT /F1 12 Tf <000100020003000400050006> Tj ET")),
        (5, obj("<< /Type /Font /Subtype /Type0 /ToUnicode 6 0 R >>")),
        (6, stream_obj("", cmap.as_bytes())),
    ]);
    assert!(read_pdf(&pdf).contains("Привет"));
}

#[test]
fn encrypted_and_non_pdf_inputs_are_refused() {
    let locked = "%PDF-1.4\n1 0 obj\n<< /Type /Catalog >>\nendobj\ntrailer\n<< /Root 1 0 R /Encrypt 2 0 R >>\n%%EOF\n";
    for bad in ["", "not a pdf", locked] {
        assert_eq!(read_pdf(bad.as_bytes()), "nothing");
    }
}

#[test]
fn damaged_pdf_never_crashes_or_reads_out_of_bounds() {
    let good = simple(stream_obj("/Filter /FlateDecode", &zlib_stored(b"BT (Safe text) Tj ET")));
    for i in 0..good.len() {
        for v in [0, 0xFF, 0x28, 0x3C] {
            let mut b = good.clone();
            b[i] = v;
            read_pdf(&b);
        }
        read_pdf(&good[..i]);
    }
}

#[test]
fn pdf_ascii_hex_decode_and_ascii85_decode_work() {
    // Both have a short name too.
    for name in ["ASCIIHexDecode", "AHx"] {
        let pdf = simple(stream_obj(&format!("/Filter /{name}"), b"4254202848692920546a204554>"));
        assert_eq!(read_pdf(&pdf), "Hi", "{name}");
    }
    for name in ["ASCII85Decode", "A85"] {
        // `(Hi) Tj ` in two groups of five.
        let pdf = simple(stream_obj(&format!("/Filter /{name}"), &ascii85(b"(Hi) Tj ")));
        assert_eq!(read_pdf(&pdf), "Hi", "{name}");
    }
    assert_eq!(read_pdf(&simple(stream_obj("/Filter /Fl", &zlib_stored(b"(Hi) Tj")))), "Hi");
}

fn ascii85(b: &[u8]) -> Vec<u8> {
    let group = |c: &[u8; 4]| {
        let v = u32::from_be_bytes(*c);
        [4, 3, 2, 1, 0].map(|p| (v / 85u32.pow(p) % 85) as u8 + b'!')
    };
    [b.as_chunks::<4>().0.iter().flat_map(group).collect(), b"~>".to_vec()].concat()
}

#[test]
fn a_page_uses_the_fonts_of_the_node_above_it_and_its_parts_are_one_text() {
    let map = "1 begincodespacerange <01> <FF> endcodespacerange 1 beginbfrange <01> <1A> <0061> endbfrange";
    // The font is chosen in the first part and used in the second.
    let pdf = one_page(
        "/Contents [4 0 R 7 0 R]",
        "/F1 12 Tf",
        &[
            (5, obj("<< /Type /Font /Subtype /TrueType /ToUnicode 6 0 R >>")),
            (6, stream_obj("", map.as_bytes())),
            (7, stream_obj("", b"BT <0304> Tj <05> Tj ET")),
        ],
    );
    assert_eq!(read_pdf(&pdf), "cde");
}

#[test]
fn a_list_of_parts_needs_no_spaces() {
    let more = [(7, stream_obj("", b"(b) Tj")), (8, stream_obj("", b"(c) Tj"))];
    assert_eq!(read_pdf(&one_page("/Contents [4 0 R7 0 R8 0 R]", "(a) Tj", &more)), "abc");
}

#[test]
fn drawings_that_a_page_uses_are_read_and_one_that_uses_itself_ends() {
    let uses = "/Resources << /XObject << /X 5 0 R >> >> /Contents 4 0 R";
    let form = "/Type /XObject /Subtype /Form /Resources << /XObject << /Y 6 0 R >> >>";
    let pdf = one_page(
        uses,
        "BT (page) Tj ET /X Do",
        &[(5, stream_obj(form, b"BT (drawing) Tj ET /Y Do")), (6, stream_obj("/Subtype /Image", b"BT (picture) Tj ET"))],
    );
    assert_eq!(read_pdf(&pdf), "page\ndrawing");
    let loops = one_page(uses, "/X Do", &[(5, stream_obj("/Subtype /Form", b"BT (a) Tj ET /X Do /X Do"))]);
    assert!(read_pdf(&loops).starts_with("part: a"));
}

#[test]
fn a_picture_in_the_middle_of_a_page_does_not_hide_what_follows() {
    assert_eq!(read_pdf(&one_page("/Contents 4 0 R", "BI /W 2 /H 2 ID ((<<[ EI BT (after) Tj ET", &[])), "after");
}

#[test]
fn text_that_cant_be_read_is_not_passed_off_as_all_of_it() {
    let font = (5, obj("<< /Type /Font /Subtype /Type0 /Encoding /Identity-H >>"));
    assert_eq!(read_pdf(&one_page("/Contents 4 0 R", "BT /F1 9 Tf <00480049> Tj ET", &[font])), "part: ");
    let lzw = (5, stream_obj("/Filter /LZWDecode", b"BT (x) Tj ET"));
    assert_eq!(read_pdf(&one_page("/Contents 5 0 R", "", &[lzw])), "part: ");
}

#[test]
fn objects_packed_into_a_stream_are_found_whatever_their_order() {
    let page = "<< /Type /Page /Contents 4 0 R >>";
    let list = format!("9 {} 8 0 ", page.len() + 1);
    let pdf = make_pdf(&[
        (4, stream_obj("", b"BT (packed page) Tj ET")),
        (7, stream_obj(&format!("/Type /ObjStm /N 2 /First {}", list.len()), format!("{list}{page} << /Type /Font >>").as_bytes())),
    ]);
    assert_eq!(read_pdf(&pdf), "packed page");
}

#[test]
fn encryption_named_in_a_cross_reference_stream_counts() {
    let xref = (9, stream_obj("/Type /XRef /Encrypt 8 0 R", b"x"));
    assert_eq!(read_pdf(&one_page("/Contents 4 0 R", "BT (x) Tj ET", &[xref])), "nothing");
}

#[test]
fn a_small_pdf_cant_ask_for_endless_work() {
    // Every page has the same large stream: unpacked each time, that would be 64 GB.
    let mut all = vec![(4, stream_obj("/Filter /FlateDecode", &zlib_stored(&vec![b' '; 4_000_000])))];
    all.extend((0..16_000).map(|i| (i + 10, obj("<< /Type /Page /Contents 4 0 R >>"))));
    let start = std::time::Instant::now();
    let got = pdf_text(&make_pdf(&all), || false).unwrap();
    assert!(!got.whole && got.text.len() < 1000 && start.elapsed().as_secs() < 60);
    // One wide range whose every code stands for a long text.
    let long = "0041".repeat(20_000);
    assert!(CMap::parse(format!("1 beginbfrange <0000> <0FFF> <{long}> endbfrange").as_bytes()).codes.is_empty());
    let trailers = "trailer << ".repeat(100_000);
    assert_eq!(read_pdf(format!("%PDF-1.4 1 0 obj << >> endobj {trailers}").as_bytes()), "nothing");
}

#[test]
fn text_that_ends_anywhere_is_no_reason_to_stop() {
    // A map of codes and the text of a page, each cut off after every one of its bytes, with and without white space after.
    let map = "1 begincodespacerange <00> <FF> endcodespacerange 2 beginbfchar <01> <0041> <02> <0042> endbfchar \
               2 beginbfrange <03> <05> <0043> <06> <07> [<0044> <0045>] <08> <07> [<00>] endbfrange";
    let page = r#"BT /F1 12 Tf 1 0 0 1 0 0 Tm (a\(b\051\) Tj <0041> Tj [(c) -200 <42>] TJ (d)' 1 2 (e)" /X << /A [1 (f)] >> BDC EMC BI /W 1 ID x EI ET"#;
    for n in 0..=map.len() {
        for end in ["", " ", "<", "["] {
            CMap::parse(format!("{}{end}", &map[..n]).as_bytes());
        }
    }
    for n in 0..=page.len() {
        for end in ["", " ", "<", "\\"] {
            read_pdf(&one_page("/Contents 4 0 R", &format!("{}{end}", &page[..n]), &[]));
        }
    }
    assert_eq!(CMap::parse(map.as_bytes()).codes.len(), 7);
}

#[test]
fn a_pdf_is_given_up_when_asked_to() {
    let pdf = one_page("/Contents 4 0 R", "BT (x) Tj ET", &[]);
    assert!(pdf_text(&pdf, || true).is_none() && pdf_text(&pdf, || false).is_some());
}

/// What unpacking stream 1 of a file costs with `left` bytes of work to spend: whether it came out, and the bytes taken.
fn cost(pdf: &[u8], left: usize) -> (bool, usize) {
    let mut doc = PdfDoc::new(pdf);
    doc.left = left;
    let got = doc.stream_bytes(doc.objs[&1]).is_some();
    (got, left - doc.left)
}

/// Stream 1 packed with `filters`, and the length of its object, which is paid for first.
fn packed(filters: &str, body: &[u8]) -> (Vec<u8>, usize) {
    let pdf = make_pdf(&[(1, stream_obj(filters, body))]);
    let size = PdfDoc::new(&pdf).objs[&1].len();
    (pdf, size)
}

#[test]
fn what_each_filter_makes_is_paid_for() {
    // 100 rows of a kind byte and 4 columns.
    let rows = zlib_stored(&[0; 500]);
    let parms = "/DecodeParms << /Predictor 12 /Columns 4 >>";
    for (filters, body, made) in [
        ("", "z".repeat(1000).into(), 1000),
        ("/Filter /ASCII85Decode", "z".repeat(1000).into(), 4000),
        ("/Filter /ASCIIHexDecode", "41".repeat(1000).into(), 1000),
        // The hex digits of a thousand `z`, to be undone twice.
        ("/Filter [/ASCIIHexDecode /ASCII85Decode]", "7A".repeat(1000).into(), 1000 + 4000),
        (&format!("/Filter /FlateDecode {parms}"), rows.clone(), 500 + 400),
    ] {
        let (pdf, size) = packed(filters, &body);
        assert_eq!(cost(&pdf, 1_000_000), (true, size + made), "{filters}");
        assert_eq!(cost(&pdf, size + made), (true, size + made), "{filters}");
        // One byte short, and nothing comes out.
        assert!(!cost(&pdf, size + made - 1).0, "{filters}");
    }
    // Another filter after rows that went past the budget has nothing left to count from.
    let (pdf, size) = packed(&format!("/Filter [/FlateDecode /ASCIIHexDecode] {parms}"), &rows);
    assert!(!cost(&pdf, size + 899).0);
}

#[test]
fn a_decoder_stops_where_its_limit_is() {
    for text in [&b"414243"[..], b"41424"] {
        let mut out = Vec::new();
        assert!(read_hex(text, 2, &mut out).is_none() && out.len() == 2);
    }
    for text in ["zzz", "!!!!!!!!!!!!!!!", "zz!!!"] {
        let mut out = Vec::new();
        assert!(!decode_ascii85(text.as_bytes(), 9, &mut out) && out.len() == 8);
    }
    let mut over = Vec::new();
    assert!(!decode_ascii85(b"uuuuu", 100, &mut over) && over.is_empty());
}

#[test]
fn unpacking_that_fails_is_not_free() {
    let cost_of = |body: &[u8]| {
        let (pdf, size) = packed("/Filter /FlateDecode", body);
        let (got, took) = cost(&pdf, 10_000_000);
        assert!(!got);
        took - size
    };
    // The checksum at the end is wrong, so all of it is unpacked and then thrown away.
    let mut bad = zlib_stored(&[b'a'; 100_000]);
    *bad.last_mut().unwrap() ^= 1;
    assert!((100_000..200_000).contains(&cost_of(&bad)));
    // The same without the zlib header: a block of 60000 bytes, then one of a kind that doesn't exist.
    assert!(cost_of(&[&[0, 0x60, 0xEA, 0x9F, 0x15][..], &[b'a'; 60_000], &[7]].concat()) >= 60_000);
    // Nonsense costs little, but something.
    assert!((4096..20_000).contains(&cost_of(b"nonsense")));
}

/// The work that reading every page of a file takes.
fn spent(pdf: &[u8]) -> usize {
    let mut doc = PdfDoc::new(pdf);
    doc.read(&|| false);
    MAX_WORK - doc.left
}

#[test]
fn a_long_list_of_parts_is_paid_for_by_every_page_that_names_it() {
    let list = format!("[{}]", "99 0 R ".repeat(1000));
    let once = one_page("/Contents 8 0 R", "", &[(8, obj(&list))]);
    let twice = [&once[..], b"9 0 obj\n<< /Type /Page /Contents 8 0 R >>\nendobj\n"].concat();
    // Two pages can't be told apart by their text, so what is left says it.
    assert!(spent(&twice) >= spent(&once) + list.len());
}

#[test]
fn lists_of_names_that_stand_by_themselves_are_paid_for() {
    let names = format!("<< {}>>", "/F 5 0 R ".repeat(1000));
    for kind in ["Font", "XObject"] {
        let pdf = one_page(&format!("/Resources << /{kind} 8 0 R >> /Contents 4 0 R"), "", &[(8, obj(&names))]);
        let mut doc = PdfDoc::new(&pdf);
        assert!(doc.resources(doc.objs[&3]).is_some() && MAX_WORK - doc.left >= names.len());
    }
}

#[test]
fn a_picture_with_a_long_dictionary_is_paid_for_each_time_it_is_used() {
    let pdf = make_pdf(&[(1, obj(&format!("<< /Subtype /Image /Pad ({}) >>", "a".repeat(2000))))]);
    let mut doc = PdfDoc::new(&pdf);
    doc.left = 1000;
    doc.draw(1, None, 0, &mut vec![], &|| false);
    assert!(!doc.whole && doc.left == 0);
}

#[test]
fn a_number_is_not_searched_for_through_a_padded_object() {
    let pdf = make_pdf(&[(1, obj(&format!("{}7", " ".repeat(1000)))), (2, obj("7"))]);
    let doc = PdfDoc::new(&pdf);
    assert_eq!((doc.resolve_int(b"1 0 R"), doc.resolve_int(b"2 0 R")), (None, Some(7)));
}

#[test]
fn a_map_of_codes_is_paid_for_by_what_it_expands_to() {
    let map = "1 beginbfrange <0000> <0FFF> <0041> endbfrange ".repeat(4);
    let pdf = make_pdf(&[(1, obj("<< /Type /Font /ToUnicode 2 0 R >>")), (2, stream_obj("", map.as_bytes()))]);
    let mut doc = PdfDoc::new(&pdf);
    assert!(doc.font(1).is_some() && doc.whole && MAX_WORK - doc.left >= 4 * 4096 * 64);
    let mut poor = PdfDoc::new(&pdf);
    poor.left = 100_000;
    assert!(poor.font(1).is_some() && !poor.whole && poor.fonts[0].cmap.is_none());
}

#[test]
fn fonts_that_name_one_map_share_it_and_all_maps_together_have_a_limit() {
    let wide = |n: usize| stream_obj("", "1 beginbfrange <0000> <0FFF> <0041> endbfrange ".repeat(n).as_bytes());
    let font = |map: u32| obj(&format!("<< /Type /Font /ToUnicode {map} 0 R >>"));
    let mut all: Vec<_> = (0..64).map(|i| (i + 1, font(100))).collect();
    all.push((100, wide(16)));
    let pdf = make_pdf(&all);
    let mut doc = PdfDoc::new(&pdf);
    (1..=64).for_each(|n| _ = doc.font(n));
    assert!(doc.whole && doc.maps.len() == 1 && doc.fonts.iter().all(|f| f.cmap.is_some()));
    assert!(MAX_WORK - doc.left < 2 * 65_536 * 64);
    // The same with a map for each: what doesn't fit is left out, and the text counts as doubtful.
    let mut all: Vec<_> = (0..20).map(|i| (i + 1, font(i + 100))).collect();
    all.extend((0..20).map(|i| (i + 100, wide(16))));
    let pdf = make_pdf(&all);
    let mut doc = PdfDoc::new(&pdf);
    (1..=20).for_each(|n| _ = doc.font(n));
    let kept: usize = doc.maps.values().flatten().map(|m| m.cost).sum();
    assert!(!doc.whole && kept + doc.maps_left == MAX_MAPS && (2..20).contains(&doc.maps.values().flatten().count()));
}

#[test]
fn a_map_with_too_many_codes_makes_the_text_doubtful() {
    for (more, whole) in [("", true), ("1 beginbfchar <0001> <0041> endbfchar", false)] {
        let map = format!("{}{more}", "1 beginbfrange <0000> <0FFF> <0041> endbfrange ".repeat(16));
        let pdf = make_pdf(&[(1, obj("<< /Type /Font /ToUnicode 2 0 R >>")), (2, stream_obj("", map.as_bytes()))]);
        let mut doc = PdfDoc::new(&pdf);
        assert!(doc.font(1).is_some() && doc.fonts[0].cmap.is_some());
        assert_eq!(doc.whole, whole);
    }
}

#[test]
fn what_is_named_but_not_there_makes_the_text_doubtful() {
    assert_eq!(read_pdf(&one_page("/Contents 99 0 R", "", &[])), "part: ");
    assert_eq!(read_pdf(&one_page("/Contents [4 0 R 99 0 R]", "BT (x) Tj ET", &[])), "part: x");
    let page = "/Resources << /XObject << /X 99 0 R >> >> /Contents 4 0 R";
    assert_eq!(read_pdf(&one_page(page, "/X Do BT (x) Tj ET", &[])), "part: x");
    // Object streams that say nothing of what is in them, or name an object that can't be.
    for (entry, list) in
        [("/First 4", "8 0 "), ("/N 1", "8 0 "), ("/N 2 /First 4", "8 0 "), ("/N 1 /First 4", "0 0 "), ("/N 1 /First 4", "8 99")]
    {
        let held = stream_obj(&format!("/Type /ObjStm {entry}"), format!("{list}<< >>").as_bytes());
        assert_eq!(read_pdf(&one_page("/Contents 4 0 R", "BT (x) Tj ET", &[(7, held)])), "part: x", "{entry} {list}");
    }
}

#[test]
fn the_properties_of_marked_content_are_not_shown() {
    let read = |content: &str| read_pdf(&one_page("/Contents 4 0 R", content, &[]));
    assert_eq!(read("/P << /MCID 0 /A <41> >> BDC Tj BT (x) Tj ET EMC"), "x");
    assert_eq!(read("BT (a) /P << /MCID 41 >> BDC Tj [(b) << /X (no) >> <63>] TJ ET"), "abc");
}

#[test]
fn a_page_is_left_half_way_when_asked() {
    let pdf = make_pdf(&[(1, stream_obj("", b"BT (x) Tj ET")), (2, stream_obj("/Subtype /Form", b"BT (form) Tj ET"))]);
    let mut doc = PdfDoc::new(&pdf);
    // Between the parts of a page.
    assert!(doc.page_body(&[1, 1], MAX_STREAM, &|| true).is_none() && doc.left == MAX_WORK);
    // Before a drawing is unpacked.
    let mut out = Vec::new();
    doc.draw(2, None, 0, &mut out, &|| true);
    assert!(out.is_empty() && doc.left == MAX_WORK);
    // In the middle of a long run of operators.
    doc.extract("(a) Tj ".repeat(5000).as_bytes(), None, 0, &mut out, &|| true);
    assert!(!out.is_empty() && out.len() < 1000);
}

#[test]
fn a_page_that_was_left_half_way_is_not_passed_off_as_read() {
    let pdf = one_page("/Contents 4 0 R", &"(a) Tj ".repeat(5000), &[]);
    // Asked at the start, before the page and before its part. Yes from the middle of the page on.
    let asked = Cell::new(0);
    let stop = || asked.replace(asked.get() + 1) >= 3;
    assert!(pdf_text(&pdf, stop).is_none() && asked.get() > 3);
    assert!(pdf_text(&pdf, || false).is_some());
}

#[test]
fn text_past_the_limit_is_not_the_whole() {
    let mut doc = PdfDoc::new(b"");
    let mut out = vec![b'a'; MAX_TEXT - 2];
    doc.extract(b"(abcdef) Tj", None, 0, &mut out, &|| false);
    assert!(out.len() >= MAX_TEXT && !doc.whole);
}

#[test]
fn a_file_that_was_saved_too_often_to_check_counts_as_locked() {
    let saved = |n| pdf_text(format!("%PDF-1.4\n1 0 obj\n<< >>\nendobj\n{}", "trailer << >>\n".repeat(n)).as_bytes(), || false);
    assert!(saved(1024).is_some() && saved(1025).is_none());
}

#[test]
fn unpacked_object_streams_dont_stay_without_limit() {
    let holding = |num: u32| {
        let text = format!("{num} 0 << /Type /Font /Padding ({}) >>", "a".repeat(100));
        stream_obj("/Type /ObjStm /N 1 /First 4", text.as_bytes())
    };
    let pdf = make_pdf(&[(1, holding(8)), (2, holding(9))]);
    for (keep, whole, streams) in [(1000, true, 2), (200, false, 1)] {
        let mut doc = PdfDoc::new(&pdf);
        doc.expand_obj_streams(keep);
        assert_eq!((doc.whole, doc.streams.len()), (whole, streams));
    }
}

#[test]
fn the_parts_of_a_page_together_have_a_limit() {
    let pdf = make_pdf(&[(1, stream_obj("", &[b'a'; 100]))]);
    let mut doc = PdfDoc::new(&pdf);
    assert!(doc.page_body(&[1, 1], 1000, &|| false).unwrap().len() == 202 && doc.whole);
    assert!(doc.page_body(&[1, 1], 150, &|| false).unwrap().len() == 101 && !doc.whole);
}

#[test]
fn a_code_that_the_map_of_its_font_leaves_out_is_not_guessed() {
    let map = "1 begincodespacerange <00> <FF> endcodespacerange 1 beginbfchar <01> <0041> endbfchar";
    let font = (5, obj("<< /Type /Font /Subtype /TrueType /ToUnicode 6 0 R >>"));
    let pdf = one_page("/Contents 4 0 R", "BT /F1 9 Tf <018F> Tj ET", &[font, (6, stream_obj("", map.as_bytes()))]);
    assert_eq!(read_pdf(&pdf), "part: A");
}

#[test]
fn a_map_of_codes_that_cant_be_read_makes_the_text_doubtful() {
    let map = b"1 beginbfchar <48> <0048> endbfchar";
    for (entry, stream, want) in [
        ("/ToUnicode 6 0 R", stream_obj("", map), "H"),
        ("/ToUnicode null", stream_obj("", map), "H"),
        ("", stream_obj("", map), "H"),
        ("/ToUnicode 6 0 R", stream_obj("/Filter /LZWDecode", map), "part: H"),
        ("/ToUnicode 6 0 R", stream_obj("/Filter /FlateDecode", b"damaged"), "part: H"),
        ("/ToUnicode 6 0 R", stream_obj("", b"no map in here"), "part: H"),
        ("/ToUnicode 7 0 R", stream_obj("", map), "part: H"),
        ("/ToUnicode /Identity-H", stream_obj("", map), "part: H"),
    ] {
        let font = (5, obj(&format!("<< /Type /Font /Subtype /TrueType {entry} >>")));
        let pdf = one_page("/Contents 4 0 R", "BT /F1 9 Tf (H) Tj ET", &[font, (6, stream)]);
        assert_eq!(read_pdf(&pdf), want, "{entry}");
    }
}

#[test]
fn how_a_stream_is_packed_is_read_or_it_counts_as_unreadable() {
    // Rows of four bytes, each after the number of its predictor. That is 2, so the second row, ` Tj `, only has the
    // differences to the first and means nothing until the settings are used.
    let rows = zlib_stored(&[2, b'(', b'h', b'i', b')', 2, 0xF8, 0xEC, 1, 0xF7]);
    let hex = b"28686929546A>";
    let plain = b"(hi) Tj";
    let parms = "<< /Predictor 12 /Columns 4 >>";
    let nine = format!("/Filter [{}]", "/ASCIIHexDecode ".repeat(9));
    for (entry, body, want) in [
        ("/Filter null", plain.to_vec(), "hi"),
        ("/Filter []", plain.to_vec(), "hi"),
        ("/Filter [ /ASCIIHexDecode ]", hex.to_vec(), "hi"),
        ("/Filter 7 0 R", hex.to_vec(), "part: "),
        ("/Filter [7 0 R]", hex.to_vec(), "part: "),
        (&nine, hex.to_vec(), "part: "),
        (&format!("/Filter /FlateDecode /DecodeParms {parms}"), rows.clone(), "hi"),
        (&format!("/Filter [/FlateDecode] /DecodeParms [{parms}]"), rows.clone(), "hi"),
        (&format!("/Filter [/FlateDecode] /DecodeParms [ null {parms} ]"), zlib_stored(plain), "hi"),
        ("/Filter [/FlateDecode] /DecodeParms []", zlib_stored(plain), "hi"),
        ("/Filter /FlateDecode /DecodeParms null", zlib_stored(plain), "hi"),
        ("/Filter /FlateDecode /DecodeParms 7 0 R", rows.clone(), "part: "),
        ("/Filter [/FlateDecode] /DecodeParms [7 0 R]", rows.clone(), "part: "),
    ] {
        assert_eq!(read_pdf(&simple(stream_obj(entry, &body))), want, "{entry}");
    }
    // The second filter has the second settings.
    let twice: String = rows.iter().map(|c| format!("{c:02x}")).collect();
    let entry = format!("/Filter [/ASCIIHexDecode /FlateDecode] /DecodeParms [null {parms}]");
    assert_eq!(read_pdf(&simple(stream_obj(&entry, twice.as_bytes()))), "hi");
}

/// Files of many kinds, for `write_questions`.
pub(crate) fn samples() -> Vec<Vec<u8>> {
    let text = b"BT /F1 12 Tf 1 0 0 1 0 0 Tm (a\\(b\\051\\) Tj <0102> Tj [(c) -200 <03>] TJ (d)' 1 2 (e)\" BI /W 1 ID x EI (\x93q\x94 \xE9) Tj ET /X Do";
    let map = "1 begincodespacerange <00> <FF> endcodespacerange 2 beginbfchar <01> <0041> <02> <041F0440> endbfchar \
               2 beginbfrange <03> <05> <0043> <06> <07> [<0044> <0045>] endbfrange";
    let packed = |b: &[u8]| miniz_oxide::deflate::compress_to_vec_zlib(b, 6);
    let mut out = Vec::new();
    for entry in ["", "/Filter /FlateDecode", "/Filter [/ASCIIHexDecode /FlateDecode]", "/Filter /ASCII85Decode", "/Filter /LZWDecode"] {
        let body = match entry {
            "/Filter /FlateDecode" => packed(text),
            "/Filter [/ASCIIHexDecode /FlateDecode]" => packed(text).iter().map(|b| format!("{b:02X}")).collect::<String>().into(),
            "/Filter /ASCII85Decode" => ascii85(text),
            _ => text.to_vec(),
        };
        out.push(make_pdf(&[
            (1, obj("<< /Type /Catalog /Pages 2 0 R >>")),
            (2, obj("<< /Type /Pages /Kids [3 0 R 13 0 R] /Count 2 /Resources << /Font << /F1 5 0 R >> /XObject << /X 7 0 R >> >> >>")),
            (3, obj("<< /Type /Page /Parent 2 0 R /Contents [4 0 R 8 0 R] >>")),
            (4, stream_obj(entry, &body)),
            (5, obj("<< /Type /Font /Subtype /TrueType /ToUnicode 6 0 R >>")),
            (6, stream_obj("/Filter /FlateDecode", &packed(map.as_bytes()))),
            (7, stream_obj("/Subtype /Form", b"BT (in a form) Tj ET")),
            (8, stream_obj("", b"BT (more) Tj T* (lines) Tj ET")),
            (13, obj("<< /Type /Page /Parent 2 0 R /Contents 14 0 R /Resources 9 0 R >>")),
            (14, stream_obj("", b"BT /F2 9 Tf (second \\320\\041 page) Tj ET")),
            (9, obj("<< /Font << /F2 10 0 R >> >>")),
            (10, obj("<< /Type /Font /Subtype /Type1 /Encoding /WinAnsiEncoding >>")),
        ]));
    }
    // Objects in a stream, as newer files have them.
    let list = [(2, "<< /Type /Pages /Kids [3 0 R] >>"), (3, "<< /Type /Page /Parent 2 0 R /Contents 4 0 R >>")];
    let (mut heads, mut bodies) = (String::new(), String::new());
    for (num, body) in list {
        heads += &format!("{num} {} ", bodies.len());
        bodies += &format!("{body} ");
    }
    let entry = format!("/Type /ObjStm /N 2 /First {} /Filter /FlateDecode", heads.len());
    out.push(make_pdf(&[(4, stream_obj("", b"BT (packed) Tj ET")), (7, stream_obj(&entry, &packed((heads + &bodies).as_bytes())))]));
    let rows: Vec<u8> = (0..60).flat_map(|i| [i % 5, 40, 65 + i, 66, 41]).collect();
    let parms = "/Filter /FlateDecode /DecodeParms << /Predictor 15 /Columns 4 >>";
    out.push(simple(stream_obj(parms, &packed(&rows))));
    out
}
