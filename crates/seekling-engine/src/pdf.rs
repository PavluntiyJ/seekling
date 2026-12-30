//! The text of PDF files, read without any component of the system or another program. The caller reads the file. Everything
//! in it is untrusted, so every offset, length, object number and packed stream is checked here.
//!
//! The functions at the top read one thing at the start of a slice, or at `at` in it, and never look past its end.

use crate::document::has_extension;
use crate::flate::{End, inflate as unpack_flate};
use crate::guard::guarded;
use crate::text::{lossy, push_char};
use std::borrow::Cow;
use std::collections::HashMap;
use std::rc::Rc;

/// Limits for one file: its size, its objects, one unpacked stream and the text.
pub const PDF_MAX_FILE: usize = 67_108_864;
pub(crate) const MAX_OBJECTS: usize = 65_536;
pub(crate) const MAX_STREAM: usize = 16_777_216;
const MAX_TEXT: usize = 16_777_216;
const MAX_CMAP: usize = 65_536;
/// The most bytes one character code stands for.
const MAX_CHAR: usize = 64;
const MAX_DEPTH: usize = 32;
const MAX_BLOCKS: usize = 200_000;
/// The highest number that an object can have.
const MAX_NUMBER: u64 = 0xFFFF_FFF0;
/// How deep a drawing may use other drawings.
const MAX_FORMS: usize = 8;
/// All the unpacking and looking up for one file together, in bytes. A few pages can ask for the same stream over and over, so
/// a limit for each stream alone would bound neither the time nor the memory. Every filter's output counts.
pub(crate) const MAX_WORK: usize = 268_435_456;
/// Of those, what may stay in memory as unpacked object streams.
const MAX_KEPT: usize = 67_108_864;
/// The most memory that the maps of codes of all fonts take, and what one code takes besides its text.
const MAX_MAPS: usize = 33_554_432;
const CODE_COST: usize = 100;
/// The most memory that one file needs besides itself: object streams and text, and those maps.
pub const PDF_KEEPS: usize = MAX_KEPT + MAX_TEXT;
pub const PDF_MAPS: usize = MAX_MAPS;

/// What could be read. Without `whole`, some of the text is missing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PdfText {
    pub text: Vec<u8>,
    pub whole: bool,
}

/// Says that nobody waits for the text any more.
type Stop<'a> = &'a dyn Fn() -> bool;

/// Whether a path has a `.pdf` extension, ignoring case.
pub fn is_pdf(path: &[u8]) -> bool {
    has_extension(path, "pdf")
}

fn is_ws(c: u8) -> bool {
    matches!(c, 0 | 9 | 10 | 12 | 13 | 32)
}
fn is_delim(c: u8) -> bool {
    matches!(c, b'(' | b')' | b'<' | b'>' | b'[' | b']' | b'{' | b'}' | b'/' | b'%')
}
/// Whether `c`, if there is one, can be next to a word.
fn is_edge(c: Option<&u8>) -> bool {
    c.is_none_or(|&c| is_ws(c) || is_delim(c))
}
fn hex_digit(c: u8) -> Option<u8> {
    char::from(c).to_digit(16).map(|d| d as u8)
}
/// Whether `what` is at `at`.
fn is_at(b: &[u8], at: usize, what: &[u8]) -> bool {
    b.get(at..).is_some_and(|b| b.starts_with(what))
}

/// Skips white space and `% ...` comments.
fn skip_ws(b: &[u8], mut at: usize) -> usize {
    while let Some(&c) = b.get(at) {
        if is_ws(c) {
            at += 1;
        } else if c == b'%' {
            while b.get(at).is_some_and(|&c| c != b'\n' && c != b'\r') {
                at += 1;
            }
        } else {
            break;
        }
    }
    at
}

/// Skips to the end of a word.
fn skip_word(b: &[u8], mut at: usize) -> usize {
    while !is_edge(b.get(at)) {
        at += 1;
    }
    at
}

pub(crate) fn read_u64(b: &[u8], at: &mut usize) -> Option<u64> {
    let start = *at;
    let mut v = 0;
    while let Some(c @ b'0'..=b'9') = b.get(*at) {
        if v > 1_000_000_000_000 {
            return None;
        }
        v = v * 10 + u64::from(c - b'0');
        *at += 1;
    }
    (*at > start).then_some(v)
}

/// Whether there is a number of -120 or less, which is a wide gap between two strings.
fn is_gap(b: &[u8], at: usize) -> bool {
    b.get(at) == Some(&b'-') && read_u64(b, &mut (at + 1)).is_some_and(|v| v >= 120)
}

/// Reads a name, which starts with `/`. Returns it decoded and without the `/`.
fn read_name(b: &[u8], at: &mut usize) -> Option<Vec<u8>> {
    if b.get(*at) != Some(&b'/') {
        return None;
    }
    *at += 1;
    let mut out = Vec::new();
    while !is_edge(b.get(*at)) {
        if let Some(&[b'#', x, y]) = b.get(*at..*at + 3)
            && let (Some(x), Some(y)) = (hex_digit(x), hex_digit(y))
        {
            if out.len() < 128 {
                out.push(x << 4 | y);
            }
            *at += 3;
            continue;
        }
        if out.len() < 128 {
            out.push(b[*at]);
        }
        *at += 1;
    }
    Some(out)
}

/// Reads a string that starts with `(`.
pub(crate) fn read_lit_string(b: &[u8], at: &mut usize) -> Vec<u8> {
    let mut out = Vec::new();
    if b.get(*at) != Some(&b'(') {
        return out;
    }
    *at += 1;
    let mut depth = 1;
    while depth > 0 && out.len() < MAX_STREAM {
        let Some(&c) = b.get(*at) else { break };
        *at += 1;
        match c {
            b'\\' => {
                let Some(&e) = b.get(*at) else { break };
                *at += 1;
                match e {
                    b'n' => out.push(b'\n'),
                    b'r' => out.push(b'\r'),
                    b't' => out.push(b'\t'),
                    b'b' => out.push(8),
                    b'f' => out.push(12),
                    b'\r' => *at += usize::from(b.get(*at) == Some(&b'\n')),
                    b'\n' => {}
                    b'0'..=b'7' => {
                        let mut v = u32::from(e - b'0');
                        for _ in 0..2 {
                            let Some(d @ b'0'..=b'7') = b.get(*at) else { break };
                            v = v * 8 + u32::from(d - b'0');
                            *at += 1;
                        }
                        out.push(v as u8);
                    }
                    _ => out.push(e),
                }
            }
            b'(' => {
                depth += 1;
                out.push(c);
            }
            b')' => {
                depth -= 1;
                if depth > 0 {
                    out.push(c);
                }
            }
            b'\r' => {
                out.push(b'\n');
                *at += usize::from(b.get(*at) == Some(&b'\n'));
            }
            _ => out.push(c),
        }
    }
    out
}

/// Puts the bytes that hex digits stand for on `out`, up to a `>`. Returns where that ends, or nothing if there would be more
/// than `limit` bytes.
fn read_hex(b: &[u8], limit: usize, out: &mut Vec<u8>) -> Option<usize> {
    let mut high = None;
    let mut at = 0;
    while let Some(&c) = b.get(at) {
        at += 1;
        if c == b'>' {
            break;
        }
        let Some(v) = hex_digit(c) else { continue };
        let Some(h) = high.take() else {
            high = Some(v);
            continue;
        };
        if out.len() >= limit {
            return None;
        }
        out.push(h << 4 | v);
    }
    if let Some(h) = high {
        if out.len() >= limit {
            return None;
        }
        out.push(h << 4);
    }
    Some(at)
}

/// Reads a string of hex digits, which starts with `<`. One that is too long takes all the rest.
fn read_hex_string(b: &[u8], at: &mut usize) -> Vec<u8> {
    let mut out = Vec::new();
    if b.get(*at) == Some(&b'<') {
        *at = read_hex(&b[*at + 1..], MAX_STREAM, &mut out).map_or(b.len(), |n| *at + 1 + n);
    }
    out
}

/// Skips one value of any kind: a word, a name, a string, a list or a dictionary.
fn skip_value(b: &[u8], at: usize, depth: usize) -> usize {
    let mut p = skip_ws(b, at);
    if p >= b.len() || depth > MAX_DEPTH {
        return b.len();
    }
    let close: &[u8] = match b[p] {
        b'(' => {
            read_lit_string(b, &mut p);
            return p;
        }
        b'<' if b.get(p + 1) == Some(&b'<') => b">>",
        b'<' => {
            read_hex_string(b, &mut p);
            return p;
        }
        b'[' => b"]",
        b'/' => return skip_word(b, p + 1),
        _ => return skip_word(b, p),
    };
    p += close.len();
    while p < b.len() {
        p = skip_ws(b, p);
        if is_at(b, p, close) {
            return p + close.len();
        }
        let next = skip_value(b, p, depth + 1);
        if next <= p {
            return b.len();
        }
        p = next;
    }
    b.len()
}

/// The value of `key` in the dictionary that `b` starts with.
pub(crate) fn dict_get<'a>(b: &'a [u8], key: &[u8]) -> Option<&'a [u8]> {
    let mut p = skip_ws(b, 0);
    if !is_at(b, p, b"<<") {
        return None;
    }
    p += 2;
    loop {
        p = skip_ws(b, p);
        let name = read_name(b, &mut p)?;
        let from = skip_ws(b, p);
        let mut to = skip_value(b, from, 0);
        // The `0 R` of a reference such as `7 0 R` belongs to the value.
        let mut r = skip_ws(b, to);
        if read_u64(b, &mut r).is_some() {
            r = skip_ws(b, r);
            if b.get(r) == Some(&b'R') && is_edge(b.get(r + 1)) {
                to = r + 1;
            }
        }
        if name == key {
            return Some(&b[from..to]);
        }
        if to <= p {
            return None;
        }
        p = to;
    }
}

/// The number of the object that a value such as `7 0 R` refers to, and where that ends.
fn read_ref(b: &[u8]) -> Option<(u32, usize)> {
    let mut p = skip_ws(b, 0);
    let num = read_u64(b, &mut p)?;
    p = skip_ws(b, p);
    read_u64(b, &mut p)?;
    p = skip_ws(b, p);
    let fits = (1..=MAX_NUMBER).contains(&num) && b.get(p) == Some(&b'R');
    fits.then_some((num as u32, p + 1))
}

/// `read_ref`, if the `R` is a word of its own.
fn whole_ref(b: &[u8]) -> Option<(u32, usize)> {
    read_ref(b).filter(|r| is_edge(b.get(r.1)))
}

fn as_ref(b: &[u8]) -> Option<u32> {
    whole_ref(b).map(|r| r.0)
}

/// The numbers of the objects that a value refers to: one, or a list of them, which some programs write without spaces.
fn collect_refs(b: &[u8]) -> Vec<u32> {
    let mut p = skip_ws(b, 0);
    if b.get(p) != Some(&b'[') {
        return as_ref(b).into_iter().collect();
    }
    let mut out = Vec::new();
    p += 1;
    while out.len() < MAX_OBJECTS {
        p = skip_ws(b, p);
        if matches!(b.get(p), None | Some(b']')) {
            break;
        }
        if let Some((num, len)) = read_ref(&b[p..]) {
            out.push(num);
            p += len;
            continue;
        }
        let next = skip_value(b, p, 0);
        if next <= p {
            break;
        }
        p = next;
    }
    out
}

/// Whether a dictionary has the name `want` under `key`.
fn has_name(b: &[u8], key: &[u8], want: &[u8]) -> bool {
    dict_get(b, key).is_some_and(|v| read_name(v, &mut skip_ws(v, 0)).is_some_and(|n| n == want))
}

/// Where the dictionary ends that `b` starts with.
fn dict_end(b: &[u8]) -> Option<usize> {
    let p = skip_ws(b, 0);
    if !is_at(b, p, b"<<") {
        return None;
    }
    let end = skip_value(b, p, 0);
    (end > p + 3).then_some(end)
}

/// The place of `what` in `b`, not before `from`.
fn find(b: &[u8], from: usize, what: &[u8]) -> Option<usize> {
    memchr::memmem::find(b.get(from..)?, what).map(|k| from + k)
}

/// Skips the end of the line after the word `stream`.
fn skip_line_end(b: &[u8], mut at: usize) -> usize {
    at += usize::from(b.get(at) == Some(&b'\r'));
    at + usize::from(b.get(at) == Some(&b'\n'))
}

/// Where the body of an object is.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Obj {
    /// Right after `obj`, and right before `endobj`.
    pub start: usize,
    pub end: usize,
    /// The unpacked stream that it is in, or none if it is in the file itself.
    pub stream: Option<u32>,
}

impl Obj {
    fn len(&self) -> usize {
        self.end - self.start
    }
}

/// Whether the file says that it is encrypted: in the trailer, or in the stream that newer files have instead.
fn is_encrypted(data: &[u8], objs: &HashMap<u32, Obj>) -> bool {
    let mut seen = 0;
    let mut at = 0;
    while let Some(i) = find(data, at, b"trailer") {
        at = i + 7;
        if i > 0 && !is_edge(data.get(i - 1)) {
            continue;
        }
        // Every saved change adds one. Nobody saves this often, and looking at each takes time.
        seen += 1;
        if seen > 1024 || dict_get(&data[at..data.len().min(i + 65_536).max(at)], b"Encrypt").is_some() {
            return true;
        }
    }
    objs.values().map(|o| &data[o.start..o.end]).any(|b| has_name(b, b"Type", b"XRef") && dict_get(b, b"Encrypt").is_some())
}

/// Finds the objects `N G obj ... endobj` in a file.
fn scan_objects(data: &[u8]) -> HashMap<u32, Obj> {
    let mut objs = HashMap::new();
    let mut at = 0;
    // Once there is no `endstream` further on, nobody has to look for one again.
    let mut more_streams = true;
    while at < data.len() && objs.len() < MAX_OBJECTS {
        if !data[at].is_ascii_digit() || (at > 0 && !is_edge(data.get(at - 1))) {
            at = if data[at] == b'%' { skip_comment(data, at) } else { at + 1 };
            continue;
        }
        let mut p = at;
        let Some(num) = read_u64(data, &mut p) else {
            at += 1;
            continue;
        };
        let mut q = skip_ws(data, p);
        if q == p || read_u64(data, &mut q).is_none() {
            at = p;
            continue;
        }
        let word = skip_ws(data, q);
        if !is_at(data, word, b"obj") || !is_edge(data.get(word + 3)) {
            at = q;
            continue;
        }
        let start = word + 3;
        let mut end = skip_ws(data, start);
        // Anything can be in a stream, so it is jumped over.
        if let Some(len) = dict_end(&data[end..]) {
            let dict = &data[end..end + len];
            end += len;
            let s = skip_ws(data, end);
            if is_at(data, s, b"stream") && matches!(data.get(s + 6), Some(b'\n' | b'\r')) {
                let body = skip_line_end(data, s + 6);
                if let Some(after) = stated_end(data, dict, body) {
                    end = after;
                } else if more_streams {
                    match find(data, body, b"endstream") {
                        Some(k) => end = k + 9,
                        None => more_streams = false,
                    }
                }
            }
        }
        let mut found = find(data, end, b"endobj");
        while let Some(k) = found.filter(|&k| k > 0 && !is_edge(data.get(k - 1))) {
            found = find(data, k + 1, b"endobj");
        }
        if (1..=MAX_NUMBER).contains(&num) {
            objs.insert(num as u32, Obj { start, end: found.unwrap_or(data.len()), stream: None });
        }
        at = found.map_or(data.len(), |k| k + 6);
    }
    objs
}

fn skip_comment(data: &[u8], at: usize) -> usize {
    data[at..].iter().position(|&c| c == b'\n' || c == b'\r').map_or(data.len(), |n| at + n)
}

/// Where the stream at `body` ends with its `endstream`, if that is where its dictionary says.
fn stated_end(data: &[u8], dict: &[u8], body: usize) -> Option<usize> {
    let length = dict_get(dict, b"Length")?;
    let mut p = 0;
    let n = read_u64(length, &mut p)? as usize;
    if skip_ws(length, p) != length.len() || n > data.len().checked_sub(body)? {
        return None;
    }
    let end = skip_ws(data, body + n);
    is_at(data, end, b"endstream").then_some(end + 9)
}

/// Undoes ASCII85 onto `out`. False if it is damaged or would be more than `limit` bytes.
fn decode_ascii85(input: &[u8], limit: usize, out: &mut Vec<u8>) -> bool {
    let mut v = 0u64;
    let mut n = 0;
    for &c in input {
        match c {
            _ if is_ws(c) => continue,
            b'~' => break,
            b'z' if n == 0 && out.len() + 4 <= limit => out.extend([0; 4]),
            33..=117 => {
                v = v * 85 + u64::from(c - 33);
                n += 1;
                if n == 5 {
                    let Ok(word) = u32::try_from(v) else { return false };
                    if out.len() + 4 > limit {
                        return false;
                    }
                    out.extend(word.to_be_bytes());
                    (v, n) = (0, 0);
                }
            }
            _ => return false,
        }
    }
    if n > 1 {
        if out.len() + n - 1 > limit {
            return false;
        }
        for _ in n..5 {
            v = v * 85 + 84;
        }
        out.extend(&(v as u32).to_be_bytes()[..n - 1]);
    }
    true
}

/// How much work it was to unpack a stream that ended badly after `n` bytes, of `limit` at most. For a damaged one it is
/// counted in steps that double.
fn wasted(n: usize, end: End, limit: usize) -> usize {
    if end != End::Bad {
        return n;
    }
    let mut step = limit.min(4096);
    while step < n {
        step = limit.min(step * 2);
    }
    step
}

/// Unpacks a Flate stream into at most `room` bytes. All that was unpacked is added to `used`, also what is of no use.
fn inflate(data: &[u8], room: usize, used: &mut usize) -> Option<Vec<u8>> {
    // Some real-world PDFs leave out the header of zlib and have only the deflate stream.
    for zlib in [true, false] {
        let limit = MAX_STREAM.min(room - *used);
        let (out, end) = unpack_flate(data, limit, Some(MAX_BLOCKS), zlib);
        if end == End::Done {
            *used += out.len();
            return Some(out);
        }
        // Without the header nothing was unpacked: the first two bytes gave it away.
        let headed = data.len() > 2 && data[0] & 15 == 8 && u16::from_be_bytes([data[0], data[1]]).is_multiple_of(31);
        if headed || !zlib {
            *used += wasted(out.len(), end, limit);
        }
    }
    None
}

/// Undoes the PNG predictors, which make each row out of the one above it.
fn unpredict_png(data: &[u8], cols: usize, bpp: usize) -> Option<Vec<u8>> {
    if cols == 0 || bpp == 0 || bpp > 16 || cols > 65_536 || !data.len().is_multiple_of(cols * bpp + 1) {
        return None;
    }
    // A row can be a megabyte wide, which nobody would count as work.
    if data.is_empty() {
        return Some(vec![]);
    }
    let width = cols * bpp;
    let mut out = Vec::with_capacity(data.len());
    let mut above = vec![0u8; width];
    for row in data.chunks_exact(width + 1) {
        let from = out.len();
        for (x, &raw) in row[1..].iter().enumerate() {
            let (left, corner) = if x >= bpp { (out[from + x - bpp], above[x - bpp]) } else { (0, 0) };
            let up = above[x];
            let guess = match row[0] {
                0 => 0,
                1 => left,
                2 => up,
                3 => left.midpoint(up),
                4 => paeth(left, up, corner),
                _ => return None,
            };
            out.push(raw.wrapping_add(guess));
        }
        above.copy_from_slice(&out[from..]);
    }
    Some(out)
}

fn paeth(a: u8, b: u8, c: u8) -> u8 {
    let p = i32::from(a) + i32::from(b) - i32::from(c);
    // Of equals the first counts.
    [a, b, c].into_iter().min_by_key(|&x| (p - i32::from(x)).abs()).unwrap_or(a)
}

/// The names of what a stream is packed with, in order. Nothing if that can't be told, such as when it is in another object:
/// the packed bytes must not pass for text.
fn read_filters(dict: &[u8]) -> Option<Vec<Vec<u8>>> {
    let mut out = Vec::new();
    let Some(v) = dict_get(dict, b"Filter") else { return Some(out) };
    let mut p = skip_ws(v, 0);
    if &v[p..] == b"null" {
        return Some(out);
    }
    if v.get(p) == Some(&b'/') {
        return Some(vec![read_name(v, &mut p)?]);
    }
    if v.get(p) != Some(&b'[') {
        return None;
    }
    p += 1;
    loop {
        p = skip_ws(v, p);
        if v.get(p) == Some(&b']') {
            return Some(out);
        }
        if out.len() >= 8 {
            return None;
        }
        out.push(read_name(v, &mut p)?);
    }
}

/// The settings of filter number `n`: one dictionary, or a list with one for each filter. Empty if there are none, and nothing
/// if they can't be read.
fn filter_parms(dict: &[u8], n: usize) -> Option<&[u8]> {
    let Some(mut v) = dict_get(dict, b"DecodeParms") else { return Some(b"") };
    if v.first() == Some(&b'[') {
        let mut at = skip_ws(v, 1);
        for _ in 0..n {
            if matches!(v.get(at), None | Some(b']')) {
                break;
            }
            at = skip_ws(v, skip_value(v, at, 0));
        }
        if v.get(at) == Some(&b']') {
            return Some(b"");
        }
        v = &v[at..skip_value(v, at, 0)];
    }
    match v {
        [b'<', ..] => Some(v),
        b"null" => Some(b""),
        _ => None,
    }
}

/// What a font says that its codes mean.
struct CMap {
    codes: HashMap<u64, String>,
    /// How many bytes a code can have.
    min_len: usize,
    max_len: usize,
    /// Entries made, which a short map can repeat over and over.
    entries: usize,
    /// There are more of them than `MAX_CMAP`.
    cut: bool,
    /// The memory it takes, about.
    cost: usize,
}

/// One to four bytes as a number that also tells how many they are, so that `00` is not `0000`.
fn code_key(b: &[u8]) -> Option<u64> {
    let fits = (1..=4).contains(&b.len());
    fits.then(|| b.iter().fold(b.len() as u64, |v, &c| v << 8 | u64::from(c)))
}

fn utf16be(b: &[u8]) -> String {
    char::decode_utf16(b.as_chunks::<2>().0.iter().map(|u| u16::from_be_bytes(*u))).map(|c| c.unwrap_or('\u{FFFD}')).collect()
}

impl CMap {
    fn code_len(&mut self, n: usize) {
        self.min_len = self.min_len.min(n);
        self.max_len = self.max_len.max(n);
    }

    fn put(&mut self, key: u64, text: &[u8]) {
        if self.entries >= MAX_CMAP {
            self.cut = true;
            return;
        }
        let text = utf16be(text);
        self.cost += CODE_COST + text.len();
        self.codes.insert(key, text);
        self.entries += 1;
    }

    fn parse(d: &[u8]) -> CMap {
        let mut cm = CMap { codes: HashMap::new(), min_len: 4, max_len: 0, entries: 0, cut: false, cost: 0 };
        let mut at = 0;
        while at < d.len() && !cm.cut {
            at = skip_ws(d, at);
            // Only words with `begin` are of interest.
            let kind = [b"begincodespacerange".as_slice(), b"beginbfchar", b"beginbfrange"].into_iter().find(|w| is_at(d, at, w));
            let Some(kind) = kind else {
                at += 1;
                continue;
            };
            at += kind.len();
            let end = [b"end".as_slice(), &kind[5..]].concat();
            while at < d.len() && !cm.cut {
                at = skip_ws(d, at);
                if is_at(d, at, &end) {
                    at += end.len();
                    break;
                }
                if d.get(at) != Some(&b'<') {
                    at += 1;
                    continue;
                }
                let lo = read_hex_string(d, &mut at);
                at = skip_ws(d, at);
                if d.get(at) != Some(&b'<') {
                    // A range without an end has nothing to go on with.
                    at += usize::from(kind == b"beginbfrange");
                    continue;
                }
                let hi = read_hex_string(d, &mut at);
                match kind {
                    b"beginbfchar" => {
                        if let Some(key) = code_key(&lo).filter(|_| hi.len() <= MAX_CHAR) {
                            cm.put(key, &hi);
                            cm.code_len(lo.len());
                        }
                    }
                    b"beginbfrange" => cm.range(d, &mut at, &lo, &hi),
                    _ if lo.len() == hi.len() && code_key(&lo).is_some() => cm.code_len(lo.len()),
                    _ => {}
                }
            }
        }
        if cm.max_len == 0 {
            cm.min_len = 1;
        }
        cm
    }

    /// Reads what the codes from `lo` to `hi` stand for: the text of the first one, or a list.
    fn range(&mut self, d: &[u8], at: &mut usize, lo: &[u8], hi: &[u8]) {
        *at = skip_ws(d, *at);
        let (Some(from), Some(to)) = (code_key(lo), code_key(hi)) else { return };
        if lo.len() != hi.len() {
            return;
        }
        if to < from || to - from > 4096 {
            *at = skip_value(d, *at, 0).max(*at + 1);
            return;
        }
        self.code_len(lo.len());
        match d.get(*at) {
            Some(b'<') => {
                let mut text = read_hex_string(d, at);
                let n = text.len();
                if !(2..=MAX_CHAR).contains(&n) {
                    return;
                }
                let last = u16::from_be_bytes([text[n - 2], text[n - 1]]);
                for (key, step) in (from..=to).zip(0..) {
                    let Some(unit) = last.checked_add(step).filter(|_| !self.cut) else { return };
                    text[n - 2..].copy_from_slice(&unit.to_be_bytes());
                    self.put(key, &text);
                }
            }
            Some(b'[') => {
                *at += 1;
                let mut key = from;
                while key <= to && self.entries < MAX_CMAP {
                    *at = skip_ws(d, *at);
                    match d.get(*at) {
                        None => return,
                        Some(b']') => {
                            *at += 1;
                            return;
                        }
                        Some(b'<') => {
                            let text = read_hex_string(d, at);
                            if text.len() <= MAX_CHAR {
                                self.put(key, &text);
                            }
                            key += 1;
                        }
                        Some(_) => *at += 1,
                    }
                }
            }
            Some(_) => *at += 1,
            None => {}
        }
    }
}

struct Font {
    cmap: Option<Rc<CMap>>,
    /// Its codes are numbers of glyphs, which mean nothing without a `cmap`.
    glyphs: bool,
}

/// What a page or a drawing calls its fonts and the drawings in it.
struct Named {
    fonts: HashMap<String, u32>,
    forms: HashMap<String, u32>,
}

/// The characters that Windows has at 0x80 to 0x9F. Above, its numbers are those of Unicode.
const WIN_ANSI_80: [char; 32] = [
    '\u{20AC}', '\u{81}', '\u{201A}', '\u{192}', '\u{201E}', '\u{2026}', '\u{2020}', '\u{2021}', '\u{2C6}', '\u{2030}', '\u{160}',
    '\u{2039}', '\u{152}', '\u{8D}', '\u{17D}', '\u{8F}', '\u{90}', '\u{2018}', '\u{2019}', '\u{201C}', '\u{201D}', '\u{2022}', '\u{2013}',
    '\u{2014}', '\u{2DC}', '\u{2122}', '\u{161}', '\u{203A}', '\u{153}', '\u{9D}', '\u{17E}', '\u{178}',
];

/// White space after white space is dropped, but the end of a line wins over a space.
fn push_space(out: &mut Vec<u8>, mark: u8) {
    let full = out.len() >= MAX_TEXT;
    match out.last_mut() {
        None => {}
        Some(last @ (b' ' | b'\n')) => {
            if mark == b'\n' {
                *last = b'\n';
            }
        }
        Some(_) if !full => out.push(mark),
        Some(_) => {}
    }
}

/// Where a picture that is written into the page itself ends. Its bytes can look like anything.
fn after_image(s: &[u8], at: usize) -> usize {
    let ends = |i: &usize| is_at(s, *i, b"EI") && is_ws(s[i - 1]) && s.get(i + 2).is_some_and(|&c| is_ws(c));
    (at..s.len()).find(ends).map_or(s.len(), |i| i + 2)
}

pub(crate) struct PdfDoc<'a> {
    raw: &'a [u8],
    pub objs: HashMap<u32, Obj>,
    streams: Vec<Vec<u8>>,
    fonts: Vec<Font>,
    font_at: HashMap<u32, usize>,
    /// The maps by the object they are in, since many fonts can name one. Nothing for those that can't be read.
    maps: HashMap<u32, Option<Rc<CMap>>>,
    /// The memory that is left for more of them.
    maps_left: usize,
    named: Vec<Named>,
    /// Where in `named` the entry of an object is: resources, or a node of the page tree that hands its own down.
    named_at: HashMap<u32, usize>,
    /// The work that is left.
    pub left: usize,
    pub whole: bool,
}

impl<'a> PdfDoc<'a> {
    pub fn new(raw: &'a [u8]) -> PdfDoc<'a> {
        PdfDoc {
            raw,
            objs: scan_objects(raw),
            streams: vec![],
            fonts: vec![],
            font_at: HashMap::new(),
            maps: HashMap::new(),
            maps_left: MAX_MAPS,
            named: vec![],
            named_at: HashMap::new(),
            left: MAX_WORK,
            whole: true,
        }
    }

    /// Takes `n` bytes of work. False once there is none left, and then the text is not whole.
    fn spend(&mut self, n: usize) -> bool {
        let enough = n <= self.left;
        self.left = self.left.saturating_sub(n);
        self.whole &= enough;
        enough
    }

    fn body(&self, o: Obj) -> &[u8] {
        &o.stream.map_or(self.raw, |k| &self.streams[k as usize])[o.start..o.end]
    }

    fn object(&self, num: u32) -> Option<Obj> {
        self.objs.get(&num).copied()
    }

    /// The number that a value is or refers to.
    pub fn resolve_int(&self, v: &[u8]) -> Option<u64> {
        let b = match as_ref(v) {
            // A number is short. An object padded to megabytes must not be read through each time it is asked for.
            Some(num) => {
                let b = self.body(self.object(num)?);
                &b[..b.len().min(256)]
            }
            None => v,
        };
        read_u64(b, &mut skip_ws(b, 0))
    }

    /// The unpacked bytes of a stream.
    pub fn stream_bytes(&mut self, o: Obj) -> Option<Vec<u8>> {
        if o.stream.is_some() || !self.spend(o.len()) {
            return None;
        }
        let mut used = 0;
        let got = self.unpack(o, self.left, &mut used);
        if self.spend(used) { got } else { None }
    }

    /// Undoes what a stream is packed with. `used` counts what every step of that made, also one that failed, of which there
    /// may be `room` bytes.
    fn unpack(&self, o: Obj, room: usize, used: &mut usize) -> Option<Vec<u8>> {
        let b = self.body(o);
        let dend = dict_end(b)?;
        let dict = &b[..dend];
        let word = skip_ws(b, dend);
        if !is_at(b, word, b"stream") || word + 6 >= b.len() {
            return None;
        }
        let from = skip_line_end(b, word + 6);
        let room_for = |n: &u64| *n <= (b.len() - from) as u64;
        let to = match dict_get(dict, b"Length").and_then(|v| self.resolve_int(v)).filter(room_for) {
            Some(n) if from + (n as usize) < b.len() => from + n as usize,
            _ => {
                let end = find(b, from, b"endstream").unwrap_or(b.len());
                from + b[from..end].iter().rposition(|&c| c != b'\n' && c != b'\r').map_or(0, |n| n + 1)
            }
        };
        if to - from > MAX_STREAM {
            return None;
        }
        let filters = read_filters(dict)?;
        if filters.is_empty() {
            *used += to - from;
        }
        let mut cur = Cow::Borrowed(&b[from..to]);
        for (n, filter) in filters.iter().enumerate() {
            let limit = MAX_STREAM.min(room - *used);
            match &filter[..] {
                b"FlateDecode" | b"Fl" => cur = Cow::Owned(inflate(&cur, room, used)?),
                b"ASCIIHexDecode" | b"AHx" | b"ASCII85Decode" | b"A85" => {
                    let mut next = Vec::new();
                    let ok = match &filter[..] {
                        b"ASCIIHexDecode" | b"AHx" => read_hex(&cur, limit, &mut next).is_some(),
                        _ => decode_ascii85(&cur, limit, &mut next),
                    };
                    *used += next.len();
                    if !ok {
                        return None;
                    }
                    cur = Cow::Owned(next);
                    continue;
                }
                _ => return None,
            }
            let parms = filter_parms(dict, n)?;
            let setting = |key: &[u8]| dict_get(parms, key).and_then(|v| self.resolve_int(v));
            if !(10..=15).contains(&setting(b"Predictor").unwrap_or(1)) {
                continue;
            }
            let bits = setting(b"BitsPerComponent").unwrap_or(8);
            let colors = setting(b"Colors").unwrap_or(1);
            if colors > 32 || bits > 16 {
                return None;
            }
            let bpp = (colors * bits).div_ceil(8) as usize;
            let Some(fixed) = unpredict_png(&cur, setting(b"Columns").unwrap_or(1) as usize, bpp) else {
                *used += cur.len().min(room - *used);
                return None;
            };
            // No longer than what went in, so the work is bounded before it is counted.
            if fixed.len() > room - *used {
                *used = room;
                return None;
            }
            *used += fixed.len();
            cur = Cow::Owned(fixed);
        }
        Some(cur.into_owned())
    }

    /// Unpacks the streams that hold other objects, `keep` bytes of them at most, and notes where those are.
    pub fn expand_obj_streams(&mut self, keep: usize) {
        let mut packed: Vec<Obj> = self.objs.values().copied().filter(|&o| has_name(self.body(o), b"Type", b"ObjStm")).collect();
        // Later ones in the file replace earlier ones.
        packed.sort_unstable_by_key(|o| std::cmp::Reverse(o.start));
        let mut kept = 0;
        for o in packed {
            let number = |key: &[u8]| dict_get(self.body(o), key).and_then(|v| self.resolve_int(v));
            let (Some(count), Some(first)) = (number(b"N"), number(b"First")) else {
                self.whole = false;
                continue;
            };
            let Some(buf) = self.stream_bytes(o) else {
                self.whole = false;
                continue;
            };
            if first > buf.len() as u64 || count > MAX_OBJECTS as u64 {
                self.whole = false;
                continue;
            }
            kept += buf.len();
            if kept > keep {
                self.whole = false;
                break;
            }
            // Number and place of each. One ends where the next in the stream begins, whatever their order in the list.
            let (list, objects) = buf.split_at(first as usize);
            let mut p = 0;
            let mut next = || {
                p = skip_ws(list, p);
                read_u64(list, &mut p)
            };
            let mut pairs = Vec::new();
            for _ in 0..count {
                let (Some(num), Some(off)) = (next(), next()) else {
                    self.whole = false;
                    break;
                };
                if !(1..=MAX_NUMBER).contains(&num) || off > objects.len() as u64 {
                    self.whole = false;
                    break;
                }
                pairs.push((list.len() + off as usize, num as u32));
            }
            pairs.sort_by_key(|p| p.0);
            let stream = Some(self.streams.len() as u32);
            let ends = pairs.iter().skip(1).map(|p| p.0).chain([buf.len()]);
            for (&(start, num), end) in pairs.iter().zip(ends) {
                if self.objs.contains_key(&num) {
                    continue;
                }
                if self.objs.len() >= MAX_OBJECTS {
                    self.whole = false;
                    break;
                }
                self.objs.insert(num, Obj { start, end, stream });
            }
            self.streams.push(buf);
        }
    }

    /// The place in `fonts` of the font with this object number.
    pub fn font(&mut self, num: u32) -> Option<usize> {
        if let Some(&at) = self.font_at.get(&num) {
            return Some(at);
        }
        let b = self.body(self.object(num)?);
        let glyphs = has_name(b, b"Subtype", b"Type0");
        // `null` is the same as leaving it out. A name such as /Identity-H is a map this reader doesn't have.
        let map = dict_get(b, b"ToUnicode").filter(|v| v != b"null");
        let mapped = map.is_some();
        let cmap = map.and_then(as_ref).and_then(|m| self.map(m));
        // The font says what its codes mean and that can't be read: whatever is made of them may be wrong.
        if mapped && cmap.is_none() {
            self.whole = false;
        }
        self.fonts.push(Font { cmap, glyphs });
        self.font_at.insert(num, self.fonts.len() - 1);
        Some(self.fonts.len() - 1)
    }

    /// The map of codes in the object with this number.
    fn map(&mut self, num: u32) -> Option<Rc<CMap>> {
        if let Some(known) = self.maps.get(&num) {
            return known.clone();
        }
        let mut made = None;
        if let Some(bytes) = self.object(num).and_then(|o| self.stream_bytes(o)) {
            let cm = CMap::parse(&bytes);
            self.whole &= !cm.cut;
            // What it expands to is work as well, and memory that stays.
            if self.spend(cm.entries * 64) && cm.entries > 0 && cm.cost <= self.maps_left {
                self.maps_left -= cm.cost;
                made = Some(Rc::new(cm));
            }
        }
        self.maps.insert(num, made.clone());
        made
    }

    /// Decodes the bytes of a string as its font means them.
    fn decode(&mut self, b: &[u8], font: Option<usize>, out: &mut Vec<u8>) {
        if out.len() >= MAX_TEXT {
            self.whole = false;
            return;
        }
        let font = font.map(|at| &self.fonts[at]);
        if let Some(cm) = font.and_then(|f| f.cmap.as_deref()) {
            let mut i = 0;
            while i < b.len() && out.len() < MAX_TEXT {
                let longest = cm.max_len.min(b.len() - i);
                let hit = (cm.min_len..=longest).rev().find_map(|n| Some((n, cm.codes.get(&code_key(&b[i..i + n])?)?)));
                if let Some((n, text)) = hit {
                    for &c in text.as_bytes() {
                        if c <= b' ' { push_space(out, b' ') } else { out.push(c) }
                    }
                    i += n;
                    continue;
                }
                // Without a place in the map, only a code of one byte can still be read.
                if cm.min_len == 1 && (0x20..0x7F).contains(&b[i]) {
                    out.push(b[i]);
                } else {
                    self.whole = false;
                }
                i += cm.min_len;
            }
            return;
        }
        // Pictures of letters, as far as anybody can tell.
        if font.is_some_and(|f| f.glyphs) {
            self.whole = false;
            return;
        }
        for &c in b {
            match c {
                0..=b' ' => push_space(out, b' '),
                0x7F => {}
                _ if out.len() >= MAX_TEXT => {}
                0x80..=0x9F => push_char(out, WIN_ANSI_80[usize::from(c - 0x80)]),
                _ => push_char(out, c.into()),
            }
        }
    }

    /// The names in a dictionary, or in the one that a value refers to, and the objects they stand for.
    fn names(&self, v: Option<&[u8]>) -> HashMap<String, u32> {
        let mut out = HashMap::new();
        let Some(v) = v else { return out };
        let b = match as_ref(v) {
            None => v,
            Some(num) => match self.object(num) {
                Some(o) => self.body(o),
                None => return out,
            },
        };
        let mut p = skip_ws(b, 0);
        if !is_at(b, p, b"<<") {
            return out;
        }
        p += 2;
        while out.len() < MAX_OBJECTS {
            p = skip_ws(b, p);
            let Some(name) = read_name(b, &mut p) else { break };
            let at = skip_ws(b, p);
            let next = match whole_ref(&b[at..]) {
                Some((num, len)) => {
                    out.insert(lossy(&name), num);
                    at + len
                }
                None => skip_value(b, at, 0),
            };
            if next <= p {
                break;
            }
            p = next;
        }
        out
    }

    /// The place in `named` of what the dictionary of an object has under `Resources`, if it has that.
    pub fn resources(&mut self, o: Obj) -> Option<usize> {
        let mut b = dict_get(self.body(o), b"Resources")?;
        let key = as_ref(b);
        if let Some(num) = key {
            if let Some(&at) = self.named_at.get(&num) {
                return Some(at);
            }
            b = self.body(self.object(num)?);
        }
        let (fonts, forms) = (dict_get(b, b"Font"), dict_get(b, b"XObject"));
        // The lists of names may be objects of their own, read again for each page that has its resources in itself.
        let lists = [fonts, forms].into_iter().flatten().filter_map(|v| self.object(as_ref(v)?));
        let cost = b.len() + lists.map(|o| o.len()).sum::<usize>();
        let made = Named { fonts: self.names(fonts), forms: self.names(forms) };
        if !self.spend(cost + 256) {
            return None;
        }
        let at = self.named.len();
        self.named.push(made);
        if let Some(num) = key {
            self.named_at.insert(num, at);
        }
        Some(at)
    }

    /// The resources of a page, or of the nearest node above it in the page tree that has some.
    fn page_resources(&mut self, page: Obj) -> Option<usize> {
        if let Some(at) = self.resources(page) {
            return Some(at);
        }
        let mut at = page;
        for _ in 0..MAX_DEPTH {
            let num = as_ref(dict_get(self.body(at), b"Parent")?)?;
            if let Some(&got) = self.named_at.get(&num) {
                return Some(got);
            }
            at = self.object(num)?;
            if !self.spend(at.len()) {
                return None;
            }
            if let Some(got) = self.resources(at) {
                self.named_at.insert(num, got);
                return Some(got);
            }
        }
        None
    }

    /// Shows a string, or the strings of a list. A wide gap between two is a space.
    fn show(&mut self, s: &[u8], font: Option<usize>, out: &mut Vec<u8>) {
        match s[0] {
            b'(' => return self.decode(&read_lit_string(s, &mut 0), font, out),
            b'<' => return self.decode(&read_hex_string(s, &mut 0), font, out),
            _ => {}
        }
        let mut at = 1;
        loop {
            at = skip_ws(s, at);
            let start = at;
            match s.get(at) {
                None | Some(b']') => return,
                Some(b'(') => self.decode(&read_lit_string(s, &mut at), font, out),
                Some(b'<') if !is_at(s, at, b"<<") => self.decode(&read_hex_string(s, &mut at), font, out),
                Some(_) => {
                    if is_gap(s, at) {
                        push_space(out, b' ');
                    }
                    at = skip_value(s, at, 0);
                }
            }
            if at <= start {
                return;
            }
        }
    }

    /// Adds the text of a page or a drawing to `out`.
    pub fn extract(&mut self, s: &[u8], named: Option<usize>, depth: usize, out: &mut Vec<u8>, stop: Stop) {
        let mut at = 0;
        let mut font = None;
        let mut name = String::new();
        // The last string or list. It is read once the operator after it says that it is shown.
        let mut shown: &[u8] = b"";
        let mut steps = 0u32;
        while out.len() < MAX_TEXT {
            // One page can take a long time, and nobody may be waiting for it any more.
            steps += 1;
            if steps.is_multiple_of(1024) && stop() {
                return;
            }
            at = skip_ws(s, at);
            let start = at;
            let Some(&c) = s.get(at) else { break };
            if c == b'/' {
                name = lossy(&read_name(s, &mut at).unwrap_or_default());
                continue;
            }
            if matches!(c, b'(' | b'<' | b'[') {
                at = skip_value(s, at, 0).max(start + 1);
                // The properties of marked content are nothing that is shown.
                if !is_at(s, start, b"<<") {
                    shown = &s[start..at];
                }
                continue;
            }
            at = skip_word(s, at).max(start + 1);
            match &s[start..at] {
                b"Tf" => {
                    let num = named.and_then(|k| self.named[k].fonts.get(&name).copied());
                    font = num.and_then(|n| self.font(n));
                }
                op @ (b"Tj" | b"TJ" | b"'" | b"\"") => {
                    if op[0] != b'T' {
                        push_space(out, b'\n');
                    }
                    if !shown.is_empty() {
                        self.show(shown, font, out);
                    }
                    shown = b"";
                }
                b"ET" => push_space(out, b'\n'),
                b"Td" | b"TD" | b"T*" | b"Tm" => push_space(out, b' '),
                b"ID" => at = after_image(s, at),
                b"Do" => {
                    if let Some(num) = named.and_then(|k| self.named[k].forms.get(&name).copied()) {
                        self.draw(num, named, depth, out, stop);
                    }
                }
                _ => {}
            }
        }
        if out.len() >= MAX_TEXT {
            self.whole = false;
        }
    }

    /// Adds the text of a drawing that a page uses. Pictures have none.
    pub fn draw(&mut self, num: u32, named: Option<usize>, depth: usize, out: &mut Vec<u8>, stop: Stop) {
        if stop() {
            return;
        }
        let Some(o) = self.object(num) else {
            self.whole = false;
            return;
        };
        if o.stream.is_some() || !self.spend(64) {
            return;
        }
        // Its dictionary is read each time it is used, also that of a picture, and it may be long.
        if !self.spend(dict_end(self.body(o)).unwrap_or(o.len())) || !has_name(self.body(o), b"Subtype", b"Form") {
            return;
        }
        let body = if depth < MAX_FORMS { self.stream_bytes(o) } else { None };
        let Some(body) = body else {
            self.whole = false;
            return;
        };
        let own = self.resources(o);
        push_space(out, b'\n');
        self.extract(&body, own.or(named), depth + 1, out, stop);
    }

    /// The content streams of a page as one text, of at most `limit` bytes: what one begins, such as a font, goes on in the
    /// next. Nothing once `stop` says so.
    pub fn page_body(&mut self, parts: &[u32], limit: usize, stop: Stop) -> Option<Vec<u8>> {
        let mut body = Vec::new();
        for &num in parts {
            if stop() {
                return None;
            }
            let Some(o) = self.object(num) else {
                self.whole = false;
                continue;
            };
            let Some(mut more) = self.stream_bytes(o) else {
                self.whole = false;
                continue;
            };
            if body.len() + more.len() > limit {
                self.whole = false;
                break;
            }
            body.append(&mut more);
            body.push(b'\n');
        }
        Some(body)
    }

    /// The numbers of the content streams of a page.
    fn contents(&mut self, page: Obj) -> Vec<u32> {
        let parts = dict_get(self.body(page), b"Contents").map(collect_refs).unwrap_or_default();
        // A reference can lead to a list of them.
        let &[num] = &parts[..] else { return parts };
        let Some(o) = self.object(num) else { return parts };
        let b = self.body(o);
        let p = skip_ws(b, 0);
        if b.get(p) != Some(&b'[') {
            return parts;
        }
        // Many pages can name one long list.
        if self.spend(o.len() - p) { collect_refs(self.body(o)) } else { vec![] }
    }

    /// The text of every page. Nothing once `stop` says so.
    pub fn read(&mut self, stop: Stop) -> Option<Vec<u8>> {
        if self.objs.len() >= MAX_OBJECTS {
            self.whole = false;
        }
        self.expand_obj_streams(MAX_KEPT);
        let is_page = |o: Obj| has_name(self.body(o), b"Type", b"Page");
        let mut pages: Vec<(u32, Obj)> = self.objs.iter().map(|(&num, &o)| (num, o)).filter(|p| is_page(p.1)).collect();
        if pages.is_empty() {
            self.whole = false;
        }
        pages.sort_unstable_by_key(|p| p.0);
        let mut out = Vec::new();
        for (_, page) in pages {
            if stop() {
                return None;
            }
            if out.len() >= MAX_TEXT || self.left == 0 {
                self.whole = false;
                break;
            }
            let parts = self.contents(page);
            let body = self.page_body(&parts, MAX_STREAM, stop)?;
            let named = self.page_resources(page);
            self.extract(&body, named, 0, &mut out, stop);
            push_space(&mut out, b'\n');
        }
        // A page that was left half way must not pass for one that was read.
        if stop() { None } else { Some(out) }
    }
}

/// The text of a PDF file, page by page. Nothing if it is no PDF, too large or encrypted, or once `stop` says so.
pub fn pdf_text(data: &[u8], stop: impl Fn() -> bool) -> Option<PdfText> {
    guarded(|| {
        if data.len() > PDF_MAX_FILE || find(&data[..data.len().min(1024)], 0, b"%PDF-").is_none() {
            return None;
        }
        let mut doc = PdfDoc::new(data);
        if doc.objs.is_empty() || is_encrypted(data, &doc.objs) || stop() {
            return None;
        }
        let text = doc.read(&stop)?;
        Some(PdfText { text, whole: doc.whole })
    })
}

#[cfg(test)]
#[path = "tests/pdf.rs"]
pub(crate) mod tests;
