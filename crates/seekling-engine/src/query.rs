//! The query language. `docs/QUERY.md` describes it for users.
//!
//! ```text
//! or    := and ('|' and)*
//! and   := unary+
//! unary := '!' unary | '<' or '>' | term
//! ```

use crate::content::Encoding;
use crate::index::*;
use crate::search::is_word_byte;
use crate::text::{fold, fold_owned, fold_text, has_wide, lossy, lower, push_char};
use regex::bytes::{Regex, RegexBuilder};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Leaf {
    /// Every row.
    All,
    /// The name contains this folded text.
    Name {
        text: Vec<u8>,
        ascii: bool,
    },
    /// The name is exactly this folded text.
    Exact(Vec<u8>),
    /// The name ends in this folded ASCII text. A zero byte follows the text, as it does names.
    Ends(Vec<u8>),
    /// The whole name matches a folded `*` and `?` pattern. A zero byte stands before one that is an ordinary character.
    Wild(Vec<u8>),
    /// The name matches `Query.regexes[ix]`.
    Regex(usize),
    /// The name ends in one of these folded extensions.
    Ext(Vec<Vec<u8>>),
    /// Folders, or everything but folders.
    Kind {
        dir: bool,
    },
    Size {
        lo: u64,
        hi: u64,
    },
    Date {
        lo: u32,
        hi: u32,
    },
    /// The full path contains this folded text.
    Path(Vec<u8>),
    /// The name contains this text with the same capitals.
    Case(Vec<u8>),
    /// The name starts with this folded text.
    StartWith(Vec<u8>),
    /// The name ends with this folded text.
    EndWith(Vec<u8>),
    /// The name contains this whole word (bounded by non-word characters).
    WholeWord {
        text: Vec<u8>,
        exact_case: bool,
    },
    /// At any depth below a folder whose path ends in these folded whole names.
    InFolder(Vec<u8>),
    /// Direct child of a folder with this folded name or path.
    Parent(Vec<u8>),
    /// Exact/range number of ancestor folders.
    Parents {
        lo: u64,
        hi: u64,
    },
    /// Root entry or direct child of root.
    Root,
    /// Folders with no live children.
    Empty,
    /// Name length in UTF-8 characters.
    Len {
        lo: u64,
        hi: u64,
    },
    /// File attribute flags stored in the index (`D`, `H`, `S`, `L`).
    Attrib {
        want: u8,
        mask: u8,
    },
    /// Matches any name or full path in the list (`filelist:a;b;c`, with wildcards as in `Wild`).
    FileList(Vec<Vec<u8>>),
    /// Matches rows belonging to an indexed EFU file list whose filename contains this text.
    FileListName(Vec<u8>),
    /// Opened from the results this often. `Query.counted` says how often each row was.
    Runs {
        lo: u64,
        hi: u64,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Node {
    Leaf(u32),
    Not(u32),
    And(u32, u32),
    Or(u32, u32),
}

/// What only the disk knows. It is asked about the files that pass everything else.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Ask {
    /// The file has this text in it.
    Content {
        text: Vec<u8>,
        enc: Encoding,
    },
    Created {
        lo: u32,
        hi: u32,
    },
    Accessed {
        lo: u32,
        hi: u32,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Late {
    pub ask: Ask,
    pub not: bool,
}

/// For `Query.dupe`: files that share name, size, modified date, stem, or attributes with another result.
pub const SAME_NAME: u32 = 1;
pub const SAME_SIZE: u32 = 2;
pub const SAME_MODIFIED: u32 = 4;
pub const SAME_NAME_PART: u32 = 8;
pub const SAME_ATTRIB: u32 = 16;

/// Made by `parse`, so there is always a node at `root`.
#[derive(Clone, Debug)]
pub struct Query {
    /// All of these must hold too, whatever the nodes say.
    pub late: Vec<Late>,
    pub dupe: u32,
    /// Maximum number of results to return (`0` means unlimited).
    pub limit: u64,
    pub leaves: Vec<Leaf>,
    pub nodes: Vec<Node>,
    pub regexes: Vec<Regex>,
    pub root: u32,
    /// For `runcount:`: the rows of the index at hand that were opened, and how often. Whoever searches fills it in.
    pub counted: Vec<(u32, u32)>,
}

/// What is wrong with a query, and the byte where it starts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BadQuery {
    pub at: usize,
    pub why: String,
}

impl std::fmt::Display for BadQuery {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.why)
    }
}
impl std::error::Error for BadQuery {}

fn bad<T>(at: usize, why: impl Into<String>) -> Result<T, BadQuery> {
    Err(BadQuery { at, why: why.into() })
}

/// A value that is no number, date or list of attributes. What is said about it depends on the term it is in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Malformed;

/// Local time, for `dm:today` and dates.
#[derive(Clone, Copy, Debug)]
pub struct Now {
    pub unix: i64,
    pub offset: i64,
}

const MAX_NODES: usize = 256;
const MAX_NEST: usize = 32;
/// The longest query in bytes, and the most `regex:` in one. Each may take some megabytes.
const MAX_QUERY: usize = 65_536;
const MAX_REGEXES: usize = 16;

struct Parser {
    src: Vec<u8>,
    at: usize,
    depth: usize,
    /// The open '<'.
    groups: usize,
    /// The '!' before this term.
    nots: usize,
    /// The groups with a '!' before them.
    sealed: usize,
    /// Where the first '|' was.
    either: Option<usize>,
    q: Query,
    now: Now,
}

pub fn parse(text: &str, now: Now) -> Result<Query, BadQuery> {
    parse_both("", text, now)
}

/// The rows that pass both queries. Errors are about `text`; `filter` is the program's own.
pub fn parse_both(filter: &str, text: &str, now: Now) -> Result<Query, BadQuery> {
    let q = Query { late: vec![], dupe: 0, limit: 0, leaves: vec![], nodes: vec![], regexes: vec![], root: 0, counted: vec![] };
    let mut p = Parser { src: filter.into(), at: 0, depth: 0, groups: 0, nots: 0, sealed: 0, either: None, q, now };
    let a = if filter.is_empty() { None } else { Some(p.all()?) };
    p.src = text.into();
    p.at = 0;
    // Zero bytes separate the names of an index, so a search for one would run across two names.
    if let Some(at) = p.src.iter().position(|&c| c == 0) {
        return bad(at, "a search can't contain a zero character");
    }
    if p.src.len() > MAX_QUERY {
        return bad(MAX_QUERY, "the query is too long");
    }
    let b = p.all()?;
    if let Some(at) = p.either
        && (!p.q.late.is_empty() || p.q.dupe != 0)
    {
        return bad(at, "content:, dc:, da: and dupe: can't be combined with '|'");
    }
    p.q.root = match a {
        Some(a) => p.node(Node::And(a, b))?,
        None => b,
    };
    Ok(p.q)
}

/// Words for kinds of file, and the extensions they stand for.
pub const TYPES: [(&str, &str); 7] = [
    ("doc:", "pdf;doc;docx;xls;xlsx;ppt;pptx;odt;ods;odp;txt;md;rtf;csv;epub"),
    ("pic:", "png;jpg;jpeg;gif;webp;bmp;svg;ico;tif;tiff;heic;avif;psd;raw"),
    ("video:", "mp4;mkv;avi;mov;wmv;webm;m4v;mpg;mpeg;flv"),
    ("audio:", "mp3;flac;wav;ogg;m4a;aac;wma;opus;mid"),
    ("zip:", "zip;7z;rar;tar;gz;xz;bz2;zst;iso;cab"),
    ("exe:", "exe;msi;bat;cmd;ps1;lnk;msix;appx"),
    ("image:", "png;jpg;jpeg;gif;webp;bmp;svg;ico;tif;tiff;heic;avif;psd;raw"),
];

/// Characters that mean something in a search, written out so that they don't.
const SPELLED: [(&str, char); 8] =
    [("quot:", '"'), ("apos:", '\''), ("amp:", '&'), ("lt:", '<'), ("gt:", '>'), ("sp:", ' '), ("vert:", '|'), ("excl:", '!')];

const PREFIXES: [&str; 47] = [
    "content:",
    "utf8content:",
    "utf16content:",
    "utf16lecontent:",
    "utf16becontent:",
    "ansicontent:",
    "dc:",
    "da:",
    "dupe:",
    "sizedupe:",
    "dmdupe:",
    "datemodifieddupe:",
    "namepartdupe:",
    "attribdupe:",
    "attributesdupe:",
    "attributedupe:",
    "case:",
    "regex:",
    "ext:",
    "size:",
    "dm:",
    "date:",
    "path:",
    "file:",
    "folder:",
    "exact:",
    "files:",
    "folders:",
    "name:",
    "startwith:",
    "endwith:",
    "wholeword:",
    "ww:",
    "wfn:",
    "wholefilename:",
    "infolder:",
    "parent:",
    "parents:",
    "root:",
    "empty:",
    "len:",
    "attrib:",
    "attributes:",
    "filelist:",
    "filelistfilename:",
    "count:",
    "runcount:",
];

/// Whether a word such as `size:` means something already.
pub fn is_word(w: &str) -> bool {
    PREFIXES.contains(&w) || TYPES.iter().any(|t| t.0 == w) || SPELLED.iter().any(|s| s.0 == w)
}

fn starts_fold(s: &[u8], prefix: &str) -> bool {
    s.get(..prefix.len()).is_some_and(|b| b.eq_ignore_ascii_case(prefix.as_bytes()))
}

/// The character written out at `at`, as in `&lt:`, `&#60:`, `#60:` or `#x3c:`, and the length of that. Without the `&` a word
/// such as `lt:` counts only where no letter or digit is before it, or `default:` would lose its end.
fn spelled(s: &[u8], at: usize) -> Option<(char, usize)> {
    let i = if s[at] == b'&' { at + 1 } else { at };
    if s.get(i) == Some(&b'#') {
        let hex = matches!(s.get(i + 1), Some(b'x' | b'X'));
        let from = if hex { i + 2 } else { i + 1 };
        let base = if hex { 16 } else { 10 };
        let mut v = 0u32;
        let mut k = from;
        while k < s.len() && k - from < 7 {
            let Some(d) = char::from(s[k]).to_digit(base) else { break };
            v = v * base + d;
            k += 1;
        }
        if k == from || s.get(k) != Some(&b':') || v == 0 {
            return None;
        }
        return Some((char::from_u32(v)?, k + 1 - at));
    }
    if i == at && at > 0 && is_word_byte(s[at - 1]) {
        return None;
    }
    // The last three are only known with the `&`.
    let known = if i > at { &SPELLED[..] } else { &SPELLED[..5] };
    known.iter().find(|w| starts_fold(&s[i..], w.0)).map(|w| (w.1, i - at + w.0.len()))
}

pub(crate) fn dec_u64(s: &str) -> Result<u64, Malformed> {
    if s.is_empty() || s.len() > 20 || !s.bytes().all(|c| c.is_ascii_digit()) {
        return Err(Malformed);
    }
    s.parse().map_err(|_| Malformed)
}

fn u64_range(op: &str, text: &str) -> Result<(u64, u64), Malformed> {
    if let Some((a, b)) = text.split_once("..") {
        if !op.is_empty() {
            return Err(Malformed);
        }
        return Ok((if a.is_empty() { 0 } else { dec_u64(a)? }, if b.is_empty() { u64::MAX } else { dec_u64(b)? }));
    }
    let v = dec_u64(text)?;
    match op {
        // Nothing is more than the most, and there is nothing in 1 to 0.
        ">" => Ok(v.checked_add(1).map_or((1, 0), |lo| (lo, u64::MAX))),
        ">=" => Ok((v, u64::MAX)),
        "<" => Ok(below(v)),
        "<=" => Ok((0, v)),
        "" | "=" => Ok((v, v)),
        _ => Err(Malformed),
    }
}

/// The numbers less than `v`. For 0 there are none, and neither are there in 1 to 0.
fn below(v: u64) -> (u64, u64) {
    if v == 0 { (1, 0) } else { (0, v - 1) }
}

fn attributes(text: &str) -> Result<(u8, u8), Malformed> {
    let (mut want, mut mask, mut neg) = (0, 0, false);
    for c in text.bytes() {
        let bit = match fold(c) {
            b'!' | b'-' => {
                neg = true;
                continue;
            }
            b'd' => F_DIR,
            b'h' => F_HIDDEN,
            b's' => F_SYSTEM,
            b'l' => F_REPARSE,
            _ => return Err(Malformed),
        };
        // Both set and not set.
        if mask & bit != 0 && neg == (want & bit != 0) {
            return Err(Malformed);
        }
        mask |= bit;
        if !neg {
            want |= bit;
        }
        neg = false;
    }
    if mask == 0 || neg { Err(Malformed) } else { Ok((want, mask)) }
}

fn content_enc(key: &str) -> Option<Encoding> {
    match key {
        "content:" => Some(Encoding::Auto),
        "utf8content:" => Some(Encoding::Utf8),
        "utf16content:" | "utf16lecontent:" => Some(Encoding::Utf16Le),
        "utf16becontent:" => Some(Encoding::Utf16Be),
        "ansicontent:" => Some(Encoding::Ansi),
        _ => None,
    }
}

fn dupe_flag(key: &str) -> u32 {
    match key {
        "dupe:" => SAME_NAME,
        "sizedupe:" => SAME_SIZE,
        "dmdupe:" | "datemodifieddupe:" => SAME_MODIFIED,
        "namepartdupe:" => SAME_NAME_PART,
        "attribdupe:" | "attributesdupe:" | "attributedupe:" => SAME_ATTRIB,
        _ => 0,
    }
}

/// What is between the marks, without the empty ones.
fn listed(w: &[u8], mark: impl Fn(u8) -> bool) -> impl Iterator<Item = &[u8]> {
    w.split(move |&c| mark(c)).filter(|t| !t.is_empty())
}

impl Parser {
    fn all(&mut self) -> Result<u32, BadQuery> {
        self.skip();
        if self.at == self.src.len() {
            return self.leaf(Leaf::All);
        }
        let root = self.either_of()?;
        if self.at < self.src.len() {
            return bad(self.at, "'>' has no matching '<'");
        }
        Ok(root)
    }

    fn skip(&mut self) {
        while let Some(b' ' | b'\t') = self.peek() {
            self.at += 1;
        }
    }

    fn peek(&self) -> Option<u8> {
        self.src.get(self.at).copied()
    }

    fn node(&mut self, n: Node) -> Result<u32, BadQuery> {
        if self.q.nodes.len() >= MAX_NODES {
            return bad(self.at, "the query is too long");
        }
        self.q.nodes.push(n);
        Ok(self.q.nodes.len() as u32 - 1)
    }

    fn leaf(&mut self, l: Leaf) -> Result<u32, BadQuery> {
        self.q.leaves.push(l);
        self.node(Node::Leaf(self.q.leaves.len() as u32 - 1))
    }

    /// A leaf, and the text after its prefix, if there is any, that the name must have too.
    fn leaf_and_text(&mut self, l: Leaf, w: Vec<u8>) -> Result<u32, BadQuery> {
        let k = self.leaf(l)?;
        if w.is_empty() {
            return Ok(k);
        }
        let t = self.leaf(text_leaf(w))?;
        self.node(Node::And(k, t))
    }

    fn either_of(&mut self) -> Result<u32, BadQuery> {
        let mut a = self.all_of()?;
        while self.peek() == Some(b'|') {
            self.either.get_or_insert(self.at);
            self.at += 1;
            let b = self.all_of()?;
            a = self.node(Node::Or(a, b))?;
        }
        Ok(a)
    }

    fn all_of(&mut self) -> Result<u32, BadQuery> {
        self.skip();
        let start = self.at;
        let mut have = None;
        while self.peek().is_some_and(|c| c != b'|' && c != b'>') {
            let b = self.unary()?;
            have = Some(match have {
                Some(a) => self.node(Node::And(a, b))?,
                None => b,
            });
            self.skip();
        }
        have.map_or_else(|| bad(start, "a search term is missing"), Ok)
    }

    fn unary(&mut self) -> Result<u32, BadQuery> {
        // The term inside the deepest group counts as one more.
        if self.depth > MAX_NEST {
            return bad(self.at, "too many nested groups");
        }
        self.depth += 1;
        let at = self.at;
        let out = match self.peek() {
            Some(b'!') => {
                self.at += 1;
                self.skip();
                if matches!(self.peek(), None | Some(b'|' | b'>')) {
                    return bad(at, "'!' needs a search term");
                }
                let group = usize::from(self.peek() == Some(b'<'));
                self.nots += 1;
                self.sealed += group;
                let a = self.unary()?;
                self.nots -= 1;
                self.sealed -= group;
                self.node(Node::Not(a))?
            }
            Some(b'<') => {
                self.at += 1;
                self.groups += 1;
                let a = self.either_of()?;
                if self.peek() != Some(b'>') {
                    return bad(at, "'<' is never closed");
                }
                self.at += 1;
                self.groups -= 1;
                a
            }
            _ => self.term()?,
        };
        self.depth -= 1;
        Ok(out)
    }

    /// Reads a word as `pattern` does, for a term without wildcards.
    fn word(&mut self, bar: bool, close: bool) -> Result<(Vec<u8>, bool), BadQuery> {
        self.pattern(bar, close).map(|(w, quoted)| (unmarked(&w), quoted))
    }

    /// Reads a word up to a space, to '|' if `bar`, and to '>' if `close`. Quotes keep all three. The second result tells if any
    /// were used. A `*` or `?` that is in quotes or written out gets a zero byte before it, which no search holds by itself.
    fn pattern(&mut self, bar: bool, close: bool) -> Result<(Vec<u8>, bool), BadQuery> {
        let mut out = Vec::new();
        let mut quoted = false;
        while let Some(c) = self.peek() {
            if c == b'"' {
                quoted = true;
                let inside = &self.src[self.at + 1..];
                let Some(n) = inside.iter().position(|&c| c == b'"') else { return bad(self.at, "the quote is never closed") };
                inside[..n].iter().for_each(|&c| mark(&mut out, c));
                self.at += n + 2;
                continue;
            }
            if c == b' ' || c == b'\t' || (bar && c == b'|') || (close && c == b'>') {
                break;
            }
            if let Some((ch, len)) = spelled(&self.src, self.at) {
                match ch {
                    '*' | '?' => mark(&mut out, ch as u8),
                    _ => push_char(&mut out, ch),
                }
                self.at += len;
                continue;
            }
            out.push(c);
            self.at += 1;
        }
        Ok((out, quoted))
    }

    /// Puts off a term until everything else is known. What stays in its place lets every row of the right kind through.
    fn put_off(&mut self, at: usize, ask: Ask, files: bool) -> Result<u32, BadQuery> {
        if self.sealed > 0 {
            return bad(at, "content:, dc: and da: can't be in a group after '!'");
        }
        if self.q.late.len() >= 8 {
            return bad(at, "too many of content:, dc: and da:");
        }
        let not = self.nots % 2 == 1;
        self.q.late.push(Late { ask, not });
        // The '!' before it turns this around too.
        if files {
            return self.leaf(Leaf::Kind { dir: not });
        }
        let all = self.leaf(Leaf::All)?;
        if not { self.node(Node::Not(all)) } else { Ok(all) }
    }

    fn term(&mut self) -> Result<u32, BadQuery> {
        let at = self.at;
        // Pick the longest matching prefix so `filelistfilename:` wins over `filelist:` and `file:`.
        let (mut key, mut exts) = ("", "");
        let known = PREFIXES.iter().map(|&k| (k, "")).chain(TYPES);
        for (k, e) in known.filter(|(k, _)| starts_fold(&self.src[at..], k)) {
            if k.len() > key.len() {
                (key, exts) = (k, e);
            }
        }
        self.at += key.len();
        match key {
            "regex:" => return self.regex(at),
            "filelist:" => {
                let (w, _) = self.pattern(false, self.groups > 0)?;
                let items: Vec<_> = listed(&w, |c| c == b'|' || c == b';').map(|t| slashes(fold_text(t))).collect();
                if items.is_empty() {
                    return bad(at, "filelist: needs names with ';' between them");
                }
                return self.leaf(Leaf::FileList(items));
            }
            "size:" | "dm:" | "date:" | "dc:" | "da:" | "len:" | "parents:" | "runcount:" => return self.compared(at, key),
            _ => {}
        }
        let (pattern, quoted) = self.pattern(true, true)?;
        let w = unmarked(&pattern);
        if let Some(enc) = content_enc(key) {
            if w.is_empty() {
                return bad(at, format!("{key} needs some text"));
            }
            return self.put_off(at, Ask::Content { text: w, enc }, true);
        }
        let dupe = dupe_flag(key);
        if dupe != 0 {
            if self.nots > 0 {
                return bad(at, format!("'!' does not go with {key}"));
            }
            self.q.dupe |= dupe;
            // Folders have no size, and every project has a `src`.
            return self.leaf_and_text(Leaf::Kind { dir: false }, pattern);
        }
        if !exts.is_empty() {
            return self.leaf_and_text(Leaf::Ext(exts.split(';').map(Into::into).collect()), pattern);
        }
        let folder = matches!(key, "folder:" | "folders:");
        let l = match key {
            "ext:" => {
                let of = |t: &[u8]| t.iter().position(|&c| c != b'.').map(|n| fold_text(&t[n..]));
                let list: Vec<_> = listed(&w, |c| c == b';').filter_map(of).collect();
                if list.is_empty() {
                    return bad(at, "ext: needs an extension such as ext:png;jpg");
                }
                Leaf::Ext(list)
            }
            "count:" if self.nots > 0 => return bad(at, "'!' does not go with count:"),
            "count:" => {
                let n = dec_u64(lossy(&w).trim_ascii()).unwrap_or(0);
                if n == 0 {
                    return bad(at, "count: needs a positive number");
                }
                self.q.limit = if self.q.limit == 0 { n } else { self.q.limit.min(n) };
                Leaf::All
            }
            "root:" => return self.leaf_and_text(Leaf::Root, pattern),
            "empty:" => return self.leaf_and_text(Leaf::Empty, pattern),
            "file:" | "files:" | "folder:" | "folders:" => return self.leaf_and_text(Leaf::Kind { dir: folder }, pattern),
            "attrib:" | "attributes:" => match attributes(lossy(&w).trim_ascii()) {
                Ok((want, mask)) => Leaf::Attrib { want, mask },
                Err(Malformed) => {
                    return bad(at, "attrib: supports D (directory), H (hidden), S (system), L (reparse link), with optional '!'");
                }
            },
            "startwith:" | "endwith:" | "wholeword:" | "ww:" | "case:" | "path:" | "name:" if w.is_empty() => {
                return bad(at, format!("{key} needs some text"));
            }
            "infolder:" | "parent:" if w.is_empty() => return bad(at, format!("{key} needs a folder path")),
            "filelistfilename:" if w.is_empty() => return bad(at, "filelistfilename: needs a list name"),
            "exact:" | "wfn:" | "wholefilename:" if w.is_empty() => return bad(at, format!("{key} needs a name")),
            // No name on any system has a `/`. The window for Linux would take this for a path.
            "name:" if w.contains(&b'/') => Leaf::Len { lo: 1, hi: 0 },
            "name:" => name_leaf(fold_owned(pattern)),
            "startwith:" => Leaf::StartWith(fold_owned(w)),
            "endwith:" => Leaf::EndWith(fold_owned(w)),
            "wholeword:" | "ww:" => Leaf::WholeWord { text: fold_owned(w), exact_case: false },
            "infolder:" => Leaf::InFolder(slashes(fold_owned(w))),
            "parent:" => Leaf::Parent(slashes(fold_owned(w))),
            "filelistfilename:" => Leaf::FileListName(slashes(fold_owned(w))),
            "path:" => Leaf::Path(slashes(fold_owned(w))),
            "exact:" | "wfn:" | "wholefilename:" => Leaf::Exact(fold_owned(w)),
            "case:" if has_wide(&w) => Leaf::Case(w),
            "case:" => {
                // The quick scan for ASCII text comes first and leaves few names to compare exactly.
                let a = self.leaf(Leaf::Name { text: fold_text(&w), ascii: true })?;
                let b = self.leaf(Leaf::Case(w))?;
                return self.node(Node::And(a, b));
            }
            _ if !w.is_empty() => text_leaf(pattern),
            _ if quoted || !key.is_empty() => Leaf::All,
            _ => return bad(at, "a search term is missing"),
        };
        self.leaf(l)
    }

    fn regex(&mut self, at: usize) -> Result<u32, BadQuery> {
        // '|' belongs to the pattern. '>' does too, unless it can close a group.
        let (w, _) = self.word(false, self.groups > 0)?;
        if w.is_empty() {
            return bad(at, "regex: needs a pattern");
        }
        if self.q.regexes.len() >= MAX_REGEXES {
            return bad(at, "too many of regex:");
        }
        let Ok(text) = String::from_utf8(w) else { return bad(at, "the pattern is not text") };
        let Ok(m) = RegexBuilder::new(&text).case_insensitive(true).build() else { return bad(at, "the regular expression is not valid") };
        self.q.regexes.push(m);
        self.leaf(Leaf::Regex(self.q.regexes.len() - 1))
    }

    /// The terms with a number or a date, which can have a comparison before it.
    fn compared(&mut self, at: usize, key: &str) -> Result<u32, BadQuery> {
        // A comparison starts with '>', so only stop on it after the first character.
        let mut op = String::new();
        while let Some(c @ (b'>' | b'<' | b'=')) = self.peek() {
            op.push(c.into());
            self.at += 1;
        }
        let (w, _) = self.word(true, true)?;
        let text = lossy(&w);
        let text = text.trim_ascii();
        // Alone it finds whatever was opened at all.
        if key == "runcount:" && text.is_empty() && op.is_empty() {
            return self.leaf(Leaf::Runs { lo: 1, hi: u64::MAX });
        }
        if text.is_empty() {
            return bad(at, format!("{key} needs a value"));
        }
        let number = |such: &str| BadQuery { at, why: format!("{key} needs a number such as {such}") };
        let l = match key {
            "size:" => size_range(&op, text).map(|(lo, hi)| Leaf::Size { lo, hi }).map_err(|_| number(">1gb or 1mb..5mb"))?,
            "len:" => u64_range(&op, text).map(|(lo, hi)| Leaf::Len { lo, hi }).map_err(|_| number(">10 or 5..20"))?,
            "parents:" => u64_range(&op, text).map(|(lo, hi)| Leaf::Parents { lo, hi }).map_err(|_| number("2 or 1..4"))?,
            "runcount:" => u64_range(&op, text).map(|(lo, hi)| Leaf::Runs { lo, hi }).map_err(|_| number(">5 or 1..4, or nothing"))?,
            _ => {
                let Ok((lo, hi)) = date_range(&op, text, self.now) else {
                    return bad(at, "dates look like 2026, 2026-12, 2026-12-26, today or yesterday");
                };
                match key {
                    "dc:" => return self.put_off(at, Ask::Created { lo, hi }, false),
                    "da:" => return self.put_off(at, Ask::Accessed { lo, hi }, false),
                    _ => Leaf::Date { lo, hi },
                }
            }
        };
        self.leaf(l)
    }
}

fn slashes(mut t: Vec<u8>) -> Vec<u8> {
    for c in &mut t {
        if *c == b'/' {
            *c = b'\\';
        }
    }
    t
}

/// Adds a character that means only itself.
fn mark(out: &mut Vec<u8>, c: u8) {
    if matches!(c, b'*' | b'?') {
        out.push(0);
    }
    out.push(c);
}

/// The text of a pattern in which no `*` or `?` means anything.
pub fn unmarked(pattern: &[u8]) -> Vec<u8> {
    pattern.iter().copied().filter(|&c| c != 0).collect()
}

/// Whether `text` is one term, by the rules that the terms of a search are read by.
pub(crate) fn is_term(text: &str) -> bool {
    let q = Query { late: vec![], dupe: 0, limit: 0, leaves: vec![], nodes: vec![], regexes: vec![], root: 0, counted: vec![] };
    let now = Now { unix: 0, offset: 0 };
    let mut p = Parser { src: text.into(), at: 0, depth: 0, groups: 0, nots: 0, sealed: 0, either: None, q, now };
    !text.starts_with(['!', '<']) && p.term().is_ok() && p.at == text.len()
}

/// A term without a word before it: with a separator it is about the path.
fn text_leaf(pattern: Vec<u8>) -> Leaf {
    let t = fold_owned(pattern);
    if t.contains(&b'\\') { Leaf::Path(unmarked(&t)) } else { name_leaf(t) }
}

/// Folded text in the name. A `*` and ASCII text after it becomes the cheaper `Ends` scan.
fn name_leaf(t: Vec<u8>) -> Leaf {
    let means = |i: usize| matches!(t[i], b'*' | b'?') && (i == 0 || t[i - 1] != 0);
    if (0..t.len()).any(means) {
        let plain = |c: &u8| c.is_ascii() && !matches!(c, 0 | b'*' | b'?');
        return match t.split_first() {
            Some((b'*', tail)) if !tail.is_empty() && tail.iter().all(plain) => Leaf::Ends([tail, &[0]].concat()),
            _ => Leaf::Wild(t),
        };
    }
    let ascii = !has_wide(&t);
    Leaf::Name { text: unmarked(&t), ascii }
}

const KB: u64 = 1024;

/// A size and how much the last digit given stands for: 1 MB for `1mb`, a tenth of that for `1.5mb`.
fn parse_size(s: &str) -> Result<(u64, u64), Malformed> {
    let t = lower(s);
    let (number, unit) = t.split_at(t.bytes().take_while(|c| c.is_ascii_digit() || *c == b'.').count());
    let mul = match unit {
        "" | "b" => 1,
        "k" | "kb" => KB,
        "m" | "mb" => KB.pow(2),
        "g" | "gb" => KB.pow(3),
        "t" | "tb" => KB.pow(4),
        _ => return Err(Malformed),
    };
    let v = number.parse::<f64>().map_err(|_| Malformed)? * mul as f64;
    if v > 9.0e18 {
        return Err(Malformed);
    }
    let digits = number.split_once('.').map_or(0, |(_, d)| d.len());
    Ok((v as u64, (0..digits).fold(mul, |step, _| (step / 10).max(1))))
}

/// The inclusive range of sizes a comparison accepts, including named sizes (`empty`, `tiny`, `small`, `medium`, `large`,
/// `huge`, `gigantic`). `size:1mb` means 1 MB up to just under 2 MB.
pub fn size_range(op: &str, text: &str) -> Result<(u64, u64), Malformed> {
    if op.is_empty() {
        match lower(text).as_str() {
            "empty" => return Ok((0, 0)),
            "tiny" => return Ok((1, 10 * KB)),
            "small" => return Ok((10 * KB + 1, 100 * KB)),
            "medium" => return Ok((100 * KB + 1, KB * KB)),
            "large" => return Ok((KB * KB + 1, 16 * KB * KB)),
            "huge" => return Ok((16 * KB * KB + 1, 128 * KB * KB)),
            "gigantic" => return Ok((128 * KB * KB + 1, u64::MAX)),
            _ => {}
        }
    }
    if let Some((a, b)) = text.split_once("..") {
        if !op.is_empty() {
            return Err(Malformed);
        }
        return Ok((if a.is_empty() { 0 } else { parse_size(a)?.0 }, if b.is_empty() { u64::MAX } else { parse_size(b)?.0 }));
    }
    let (v, unit) = parse_size(text)?;
    match op {
        ">" => Ok((v + 1, u64::MAX)),
        ">=" => Ok((v, u64::MAX)),
        "<" => Ok(below(v)),
        "<=" => Ok((0, v)),
        "=" => Ok((v, v)),
        "" => Ok((v, v + unit - 1)),
        _ => Err(Malformed),
    }
}

/// Days from 1970-01-01 to a proleptic Gregorian date.
pub fn days_from(y: i64, m: i64, d: i64) -> i64 {
    let yy = if m <= 2 { y - 1 } else { y };
    let era = yy / 400;
    let yoe = yy - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468
}

fn digits(s: &str) -> Result<i64, Malformed> {
    if s.len() > 4 { Err(Malformed) } else { dec_u64(s).map(|v| v as i64) }
}

/// The fields of a SYSTEMTIME, in UTC: year, month, weekday (left zero), day, hour, minute, second.
pub fn utc_fields(unix: u32) -> [u16; 8] {
    let (day, sec) = (unix / 86_400, unix % 86_400);
    // Days since 1 March of year 0, in 400-year cycles.
    let z = day + 719_468;
    let era = z / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + u32::from(m <= 2);
    [y, m, 0, doy - (153 * mp + 2) / 5 + 1, sec / 3600, sec / 60 % 60, sec % 60, 0].map(|v| v as u16)
}

/// First second and first second after a date word, in local time.
fn date_span(text: &str, now: Now) -> Result<(i64, i64), Malformed> {
    let t = lower(text);
    let today = (now.unix + now.offset) / 86_400;
    let days = |from: i64, to: i64| Ok((from * 86_400, to * 86_400));
    match t.as_str() {
        "today" => return days(today, today + 1),
        "yesterday" => return days(today - 1, today),
        _ => {}
    }
    let parts: Vec<&str> = t.split('-').collect();
    let y = digits(parts[0])?;
    if parts[0].len() != 4 || !(1970..=2105).contains(&y) || parts.len() > 3 {
        return Err(Malformed);
    }
    if parts.len() == 1 {
        return days(days_from(y, 1, 1), days_from(y + 1, 1, 1));
    }
    let m = digits(parts[1])?;
    if !(1..=12).contains(&m) {
        return Err(Malformed);
    }
    let end = month_end(y, m);
    if parts.len() == 2 {
        return days(days_from(y, m, 1), end);
    }
    let d = digits(parts[2])?;
    let day = days_from(y, m, d);
    if d < 1 || day >= end { Err(Malformed) } else { days(day, day + 1) }
}

/// The first day after a month.
pub(crate) fn month_end(y: i64, m: i64) -> i64 {
    if m == 12 { days_from(y + 1, 1, 1) } else { days_from(y, m + 1, 1) }
}

fn clamp_time(v: i64, now: Now) -> u32 {
    (v - now.offset).clamp(0, i64::from(u32::MAX)) as u32
}

/// The inclusive range of times a comparison accepts. Time zero means unknown, and is in no range.
pub fn date_range(op: &str, text: &str, now: Now) -> Result<(u32, u32), Malformed> {
    let (lo, hi) = date_bounds(op, text, now)?;
    Ok((lo.max(1), hi))
}

fn date_bounds(op: &str, text: &str, now: Now) -> Result<(u32, u32), Malformed> {
    if let Some((a, b)) = text.split_once("..") {
        if !op.is_empty() {
            return Err(Malformed);
        }
        let lo = if a.is_empty() { 0 } else { clamp_time(date_span(a, now)?.0, now) };
        let hi = if b.is_empty() { u32::MAX } else { clamp_time(date_span(b, now)?.1 - 1, now) };
        return Ok((lo, hi));
    }
    let (from, to) = date_span(text, now)?;
    match op {
        ">" => Ok((clamp_time(to, now), u32::MAX)),
        ">=" => Ok((clamp_time(from, now), u32::MAX)),
        "<" => Ok((0, clamp_time(from - 1, now))),
        "<=" => Ok((0, clamp_time(to - 1, now))),
        "" | "=" => Ok((clamp_time(from, now), clamp_time(to - 1, now))),
        _ => Err(Malformed),
    }
}
