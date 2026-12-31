//! The text of documents that are ZIP archives of XML: Word, Excel, PowerPoint, OpenDocument and EPUB. The caller reads the
//! file. Everything in it is untrusted, so every offset and size is checked here.

use crate::flate::{End, crc32, inflate};
use crate::guard::guarded;
use crate::text::{lossy, lower, u16_at, u32_at};

const DOCUMENTS: [&str; 15] =
    ["docx", "docm", "dotx", "dotm", "xlsx", "xlsm", "xltx", "pptx", "pptm", "ppsx", "potx", "odt", "ods", "odp", "epub"];

/// How much of the end of a file can hold the record that says where the list of its parts is.
pub const ZIP_TAIL: usize = 65_557;
/// Limits for one document: its list of parts, and a part as it is stored and unpacked.
pub const MAX_DIRECTORY: usize = 8_388_608;
pub const MAX_PACKED: usize = 33_554_432;
pub const MAX_PART: usize = 134_217_728;
/// And all of its parts together, unpacked. A few kilobytes can claim any size.
pub const MAX_TEXT: usize = 536_870_912;

/// Blocks in one packed part. Empty ones take time and make nothing.
const MAX_BLOCKS: usize = 200_000;

/// A part of a document that may hold text. `at` is where its header is.
#[derive(Clone, Copy, Debug)]
pub struct Part {
    pub at: usize,
    pub packed: usize,
    pub size: usize,
    crc: u32,
    deflated: bool,
}

/// Whether a path ends in a dot and `ext`, in any case.
pub(crate) fn has_extension(path: &[u8], ext: &str) -> bool {
    path.len() > ext.len() && {
        let (rest, tail) = path.split_at(path.len() - ext.len());
        rest.ends_with(b".") && tail.eq_ignore_ascii_case(ext.as_bytes())
    }
}

pub fn is_document(path: &[u8]) -> bool {
    DOCUMENTS.iter().any(|e| has_extension(path, e))
}

/// Where the list of parts is, and its length, from the last bytes of a file with `size` bytes.
pub fn directory(tail: &[u8], size: usize) -> Option<(usize, usize)> {
    guarded(|| {
        if tail.len() < 22 || tail.len() > size {
            return None;
        }
        let ends = |i: &usize| u32_at(tail, *i) == 0x0605_4b50 && u16_at(tail, i + 20) as usize == tail.len() - i - 22;
        let i = (0..tail.len() - 21).rev().find(ends)?;
        let (len, at) = (u32_at(tail, i + 12) as usize, u32_at(tail, i + 16) as usize);
        // Archives over 4 GB have their numbers elsewhere. No document is that large.
        (at + len <= size - tail.len() + i && len <= MAX_DIRECTORY).then_some((at, len))
    })
}

/// The parts with text. Nothing if the list is damaged, or a part is encrypted, too large or packed in another way, or if they
/// are too large together or two of them claim the same bytes.
pub fn text_parts(dir: &[u8], size: usize) -> Option<Vec<Part>> {
    guarded(|| {
        let mut out = Vec::new();
        let mut text = 0;
        let mut d = dir;
        while !d.is_empty() {
            if d.len() < 46 || u32_at(d, 0) != 0x0201_4b50 {
                return None;
            }
            let name = u16_at(d, 28) as usize;
            let next = 46 + name + u16_at(d, 30) as usize + u16_at(d, 32) as usize;
            if next > d.len() {
                return None;
            }
            if has_text(&lower(&lossy(&d[46..46 + name]))) {
                let how = u16_at(d, 10);
                let p = Part {
                    at: u32_at(d, 42) as usize,
                    packed: u32_at(d, 20) as usize,
                    size: u32_at(d, 24) as usize,
                    crc: u32_at(d, 16),
                    deflated: how == 8,
                };
                let encrypted = u16_at(d, 8) & 1 != 0;
                if encrypted || (how != 0 && how != 8) || p.packed > MAX_PACKED || p.size > MAX_PART || p.at + 30 + p.packed > size {
                    return None;
                }
                text += p.size;
                if text > MAX_TEXT {
                    return None;
                }
                out.push(p);
            }
            d = &d[next..];
        }
        let mut places: Vec<_> = out.iter().map(|p: &Part| (p.at, p.at + 30 + p.packed)).collect();
        places.sort_unstable();
        places.is_sorted_by(|a, b| a.1 <= b.0).then_some(out)
    })
}

fn has_text(name: &str) -> bool {
    // The first one names the program that wrote the document, not what is in it.
    let about = matches!(name, "docprops/app.xml" | "[content_types].xml") || name.starts_with("meta-inf/");
    !about && [".xml", ".xhtml", ".html", ".htm"].iter().any(|e| name.ends_with(e))
}

/// Where the data of a part starts, from the 30 bytes at `p.at`.
pub fn part_data(p: Part, header: &[u8], size: usize) -> Option<usize> {
    guarded(|| {
        if header.len() < 30 || u32_at(header, 0) != 0x0403_4b50 {
            return None;
        }
        let at = p.at + 30 + u16_at(header, 26) as usize + u16_at(header, 28) as usize;
        (at + p.packed <= size).then_some(at)
    })
}

/// The text of a part, or nothing if its data is damaged.
pub fn part_text(p: Part, data: Vec<u8>) -> Option<Vec<u8>> {
    guarded(|| {
        let xml = if p.deflated {
            let (xml, end) = inflate(&data, p.size, Some(MAX_BLOCKS), false);
            if end != End::Done {
                return None;
            }
            xml
        } else {
            data
        };
        (xml.len() == p.size && crc32(&xml) == p.crc).then(|| plain_text(xml))
    })
}

/// Tags that end a line.
fn is_block(name: &[u8]) -> bool {
    matches!(
        name,
        b"p" | b"h"
            | b"br"
            | b"cr"
            | b"row"
            | b"c"
            | b"si"
            | b"li"
            | b"div"
            | b"td"
            | b"th"
            | b"tr"
            | b"title"
            | b"h1"
            | b"h2"
            | b"h3"
            | b"h4"
            | b"h5"
            | b"h6"
            | b"table-cell"
            | b"line-break"
            | b"comment"
    )
}

/// XML without its tags. Paragraphs, cells and the like end up on lines of their own, and other white space is one space, so
/// that words can be looked for as they are read. Nothing gets longer, so it is done in place.
pub fn plain_text(mut b: Vec<u8>) -> Vec<u8> {
    let n = b.len();
    let (mut to, mut i) = (0, 0);
    // Inside a cell that holds a number that stands for text elsewhere.
    let mut quiet = false;
    while i < n {
        let c = b[i];
        if c == b'<' {
            if b[i..].starts_with(b"<!--") {
                i = after(&b, i + 4, b"-->");
                continue;
            }
            if b[i..].starts_with(b"<![CDATA[") {
                let end = after(&b, i + 9, b"]]>");
                let stop = if end - i >= 12 && b[..end].ends_with(b"]]>") { end - 3 } else { end };
                if !quiet {
                    b.copy_within(i + 9..stop, to);
                    to += stop - (i + 9);
                }
                i = end;
                continue;
            }
            let end = i + 1 + tag_len(&b[i + 1..]);
            let closing = b.get(i + 1) == Some(&b'/');
            let from = if closing { i + 2 } else { i + 1 };
            let name = tag_name(&b[from..end]);
            let opens = !closing && !(end > i + 1 && b[end - 1] == b'/');
            if quiet {
                quiet = !(closing && name == b"c");
            } else if opens && (name == b"style" || name == b"script") {
                // A `<` in there starts no tag.
                i = end + b[end..].windows(2).position(|w| w == b"</").unwrap_or(n - end);
                continue;
            } else if opens && name == b"c" {
                quiet = b[from..].windows(6).take(end - from).any(|w| w == b" t=\"s\"");
            }
            if is_block(name) {
                put_space(&mut b, &mut to, b'\n');
            } else if name == b"tab" || (name == b"s" && b[from] == b't') {
                put_space(&mut b, &mut to, b' ');
            }
            i = n.min(end + 1);
            continue;
        }
        if quiet {
            i += memchr::memchr(b'<', &b[i..]).unwrap_or(n - i);
            continue;
        }
        if matches!(c, b' ' | b'\t' | b'\r' | b'\n') {
            put_space(&mut b, &mut to, b' ');
            i += 1;
            continue;
        }
        // A space that doesn't break.
        if c == 0xC2 && b.get(i + 1) == Some(&0xA0) {
            put_space(&mut b, &mut to, b' ');
            i += 2;
            continue;
        }
        if c == b'&'
            && let Some((ch, len)) = entity(&b[i..])
        {
            if ch == '\u{A0}' || ch <= ' ' {
                put_space(&mut b, &mut to, b' ');
            } else {
                // Never longer than what it was written as.
                to += ch.encode_utf8(&mut b[to..i + len]).len();
            }
            i += len;
            continue;
        }
        b[to] = c;
        to += 1;
        i += 1;
        // Most of a text is letters.
        while i < n && !matches!(b[i], b'<' | b'&' | b' ' | b'\t' | b'\r' | b'\n' | 0xC2) {
            b[to] = b[i];
            to += 1;
            i += 1;
        }
    }
    b.truncate(to);
    b
}

/// How far away the `>` is that ends a tag, or the end. One between quotes doesn't.
fn tag_len(b: &[u8]) -> usize {
    let mut at = 0;
    while let Some(k) = b[at..].iter().position(|c| matches!(c, b'>' | b'"' | b'\'')) {
        at += k;
        if b[at] == b'>' {
            return at;
        }
        let Some(k) = b[at + 1..].iter().position(|&c| c == b[at]) else { break };
        at += k + 2;
    }
    b.len()
}

/// White space after white space is dropped, but the end of a line wins over a space.
fn put_space(b: &mut [u8], to: &mut usize, mark: u8) {
    if *to > 0 && matches!(b[*to - 1], b' ' | b'\n') {
        if mark == b'\n' {
            b[*to - 1] = b'\n';
        }
        return;
    }
    b[*to] = mark;
    *to += 1;
}

/// The place after the next `what`, or the end.
fn after(b: &[u8], from: usize, what: &[u8]) -> usize {
    let from = from.min(b.len());
    b[from..].windows(what.len()).position(|w| w == what).map_or(b.len(), |k| from + k + what.len())
}

/// The name of a tag without its namespace, cut at 16 bytes.
fn tag_name(tag: &[u8]) -> &[u8] {
    let mut start = 0;
    for (i, &c) in tag.iter().enumerate() {
        if c == b':' {
            start = i + 1;
        } else if c <= b' ' || c == b'/' || i - start == 16 {
            return &tag[start..i];
        }
    }
    &tag[start..]
}

/// The character that the `&…;` at the start of `b` stands for, and its length.
fn entity(b: &[u8]) -> Option<(char, usize)> {
    const NAMED: [(&[u8], char); 6] =
        [(b"&amp;", '&'), (b"&apos;", '\''), (b"&lt;", '<'), (b"&gt;", '>'), (b"&quot;", '"'), (b"&nbsp;", '\u{A0}')];
    if b.len() < 4 {
        return None;
    }
    if b[1] != b'#' {
        return NAMED.iter().find(|e| b.starts_with(e.0)).map(|e| (e.1, e.0.len()));
    }
    let hex = matches!(b[2], b'x' | b'X');
    let first = if hex { 3 } else { 2 };
    let len = b[first..].iter().take(9).position(|&c| c == b';')?;
    let mut v = 0u32;
    for &c in &b[first..first + len] {
        v = v * if hex { 16 } else { 10 } + char::from(c).to_digit(if hex { 16 } else { 10 })?;
        if v > 0x10_FFFF {
            return None;
        }
    }
    if len == 0 { None } else { Some((char::from_u32(v)?, first + len + 1)) }
}
