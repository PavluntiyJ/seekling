//! Letters: lower and upper case one character at a time, and text that is not quite UTF-8.

#[inline]
pub fn fold(b: u8) -> u8 {
    b.to_ascii_lowercase()
}

/// The simple lower case of a character, which is always one character. The only one whose full lower case is longer is the
/// dotted capital I.
#[inline]
pub(crate) fn lower_char(c: char) -> char {
    match c {
        '\0'..='\x7F' => c.to_ascii_lowercase(),
        // The basic Russian letters, which would otherwise be looked up in a table.
        'А'..='Я' => char::from_u32(c as u32 + 32).unwrap_or(c),
        'а'..='я' => c,
        '\u{130}' => 'i',
        _ => c.to_lowercase().next().unwrap_or(c),
    }
}

/// The simple upper case of a character, or itself if its upper case takes more than one, as for `ß`.
pub(crate) fn upper_char(c: char) -> char {
    // Greek letters with a small iota below: the capital has the iota beside it, and is one character too.
    match c {
        '\u{1F80}'..='\u{1FAF}' => return char::from_u32(c as u32 | 8).unwrap_or(c),
        '\u{1FB3}' | '\u{1FC3}' | '\u{1FF3}' => return char::from_u32(c as u32 + 9).unwrap_or(c),
        _ => {}
    }
    let mut up = c.to_uppercase();
    match (up.next(), up.next()) {
        (Some(one), None) => one,
        _ => c,
    }
}

/// Every character in lower case, by the same rules on every system.
pub fn lower(s: &str) -> String {
    s.chars().map(lower_char).collect()
}

pub(crate) fn lossy(b: &[u8]) -> String {
    String::from_utf8_lossy(b).into_owned()
}

/// `lossy` without a copy of what is valid, which is nearly everything.
pub(crate) fn lossy_owned(b: Vec<u8>) -> String {
    String::from_utf8(b).unwrap_or_else(|e| lossy(e.as_bytes()))
}

pub(crate) fn push_char(out: &mut Vec<u8>, c: char) {
    out.extend_from_slice(c.encode_utf8(&mut [0; 4]).as_bytes());
}

/// UTF-16 as UTF-8, with half surrogate pairs, which Windows allows in names, as three bytes each.
pub(crate) fn push_wtf8(out: &mut Vec<u8>, units: impl Iterator<Item = u16>) {
    for c in char::decode_utf16(units) {
        match c {
            Ok(c) => push_char(out, c),
            Err(e) => {
                let u = e.unpaired_surrogate();
                out.extend_from_slice(&[0xE0 | (u >> 12) as u8, 0x80 | (u >> 6 & 0x3F) as u8, 0x80 | (u & 0x3F) as u8]);
            }
        }
    }
}

pub(crate) fn has_wide(name: &[u8]) -> bool {
    !name.is_ascii()
}

/// Lower-cases ASCII and, when there is any, other text by simple case mapping. Unpaired surrogates, which Windows allows in
/// names, stay as they are.
pub fn fold_text(t: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(t.len());
    fold_into(t, &mut out);
    out
}

/// `fold_text` for a buffer that is not needed any more, which is kept if it is ASCII.
pub fn fold_owned(mut t: Vec<u8>) -> Vec<u8> {
    if t.is_ascii() {
        t.make_ascii_lowercase();
        return t;
    }
    fold_text(&t)
}

/// `fold_text` into storage that is used again and again.
pub(crate) fn fold_into(name: &[u8], buf: &mut Vec<u8>) {
    buf.clear();
    match std::str::from_utf8(name) {
        Ok(s) => fold_str(s, buf),
        Err(_) => fold_malformed(name, buf),
    }
}

fn fold_str(s: &str, out: &mut Vec<u8>) {
    for c in s.chars() {
        if c.is_ascii() { out.push(fold(c as u8)) } else { push_char(out, lower_char(c)) }
    }
}

/// Lower-cases WTF-8 text, keeping unpaired surrogate sequences as they are.
fn fold_malformed(t: &[u8], out: &mut Vec<u8>) {
    let part = |t: &[u8], out: &mut Vec<u8>| match std::str::from_utf8(t) {
        Ok(s) => fold_str(s, out),
        Err(_) => out.extend(t.iter().map(|&b| fold(b))),
    };
    let (mut from, mut at) = (0, 0);
    while at < t.len() {
        if at + 3 <= t.len() && t[at] == 0xED && t[at + 1] >= 0xA0 {
            part(&t[from..at], out);
            out.extend_from_slice(&t[at..at + 3]);
            at += 3;
            from = at;
        } else {
            at += 1;
        }
    }
    part(&t[from..], out);
}

/// Text for a terminal, which takes some characters for orders. A name can hold them, but nobody has to obey.
pub fn tame(text: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(text.len());
    for part in text.utf8_chunks() {
        part.valid().chars().for_each(|c| push_char(&mut out, if c.is_control() { '\u{FFFD}' } else { c }));
        out.extend_from_slice(part.invalid());
    }
    out
}

#[test]
fn a_terminal_gets_no_orders_from_names() {
    assert_eq!(tame("é\x1b[2J\n\u{9b}x".as_bytes()), "é\u{FFFD}[2J\u{FFFD}\u{FFFD}x".as_bytes());
    // What is no UTF-8 stays, so that the path can be used.
    assert_eq!(tame(b"a\xFFb"), b"a\xFFb");
}

pub(crate) fn u16_at(d: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([d[at], d[at + 1]])
}
pub(crate) fn u32_at(d: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(d[at..at + 4].try_into().expect("four bytes"))
}
pub(crate) fn u64_at(d: &[u8], at: usize) -> u64 {
    u64::from_le_bytes(d[at..at + 8].try_into().expect("eight bytes"))
}

#[test]
fn shortcuts_for_letters_agree_with_the_tables() {
    for c in 'а'..='я' {
        assert_eq!(Some(c), c.to_lowercase().next());
    }
    for c in 'А'..='Я' {
        assert_eq!(Some(lower_char(c)), c.to_lowercase().next());
    }
    // Only one character has a lower case that takes two.
    for c in '\0'..=char::MAX {
        assert_eq!(c.to_lowercase().count() > 1, c == '\u{130}');
    }
}
