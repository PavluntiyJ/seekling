//! What the window says.

/// The product name, in one place.
pub const NAME: &str = "Seekling";
pub const VERSION: &str = env!("SEEKLING_VERSION");

/// The filter buttons and the query each one adds.
pub const FILTERS: [(&str, &str); 8] = [
    ("All", ""),
    ("Folders", "folder:"),
    ("Documents", "ext:pdf;doc;docx;xls;xlsx;ppt;pptx;odt;ods;odp;txt;md;rtf;csv;epub"),
    ("Pictures", "ext:png;jpg;jpeg;gif;webp;bmp;svg;ico;tif;tiff;heic;avif;psd;raw"),
    ("Video", "ext:mp4;mkv;avi;mov;wmv;webm;m4v;mpg;mpeg;flv"),
    ("Audio", "ext:mp3;flac;wav;ogg;m4a;aac;wma;opus;mid"),
    ("Archives", "ext:zip;7z;rar;tar;gz;xz;bz2;zst;iso;cab"),
    ("Programs", "ext:exe;msi;bat;cmd;ps1;lnk;msix;appx"),
];

pub const HEADS: [&str; 8] = ["Name", "Path", "Size", "Type", "Modified", "Created", "Accessed", "Opened"];

pub const HOTKEYS: [&str; 4] = ["ctrl+alt+space", "ctrl+shift+space", "win+shift+f12", "ctrl+alt+f"];

pub const HELP: &str = r#"word word          both, anywhere in the name
"two words"        exactly this text
a | b     !tmp     either one; not this one
<a | b> c          grouping
*.zip   img??.png  wildcards for the whole name
ext:png;jpg        extensions
audio: video: pic: doc: zip: exe:
case:README        with these capitals
startwith: endwith: wholeword: ww: wfn:
file:  folder:src  only files, only folders
path:downloads     anywhere in the full path
infolder: parent: parents: root: empty:
len:>10  attrib:H  count:100
size:>1gb  size:10kb..2mb  size:tiny | size:huge
dm:today   dm:2026-01..2026-03
regex:^a.*z$
dupe:  sizedupe:  dmdupe:  namepartdupe:  attribdupe:
content:text       in files (incl. PDF, Office, EPUB)
utf8content: utf16content: utf16becontent: ansicontent:
filelist:a.txt;b*  filelistfilename:list.efu
dc:today   da:2026  created, last read
runcount:  runcount:>5  opened from here before
work:=path:x !tmp  then Ctrl+H: a filter of your own
&quot: &amp: &lt: &gt: &vert: &#n:  such characters

Ctrl+F  search box        Enter  open
Ctrl+Enter  open folder   Ctrl+C  copy files
Ctrl+Shift+C  copy path   Ctrl+X  cut files
F2  rename                Del  to the recycle bin
Ctrl+1 to 8  filters      F5  rescan
Ctrl+S  save the list (.csv, .efu, .txt)
Ctrl+H  saved and recent searches, own filters
"#;

/// `1234567` as `1,234,567`.
pub fn grouped(n: impl TryInto<u64>) -> String {
    let d = n.try_into().unwrap_or(u64::MAX).to_string();
    let mut out = String::new();
    for (i, c) in d.char_indices() {
        if i > 0 && (d.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    out
}

pub fn size_text(n: u64) -> String {
    if n < 1024 {
        return format!("{n} B");
    }
    let (mut unit, mut names) = (1024, ["KB", "MB", "GB", "TB", "PB", "EB"].as_slice());
    // Go up a unit before rounding would show 1024 of the smaller one.
    while names.len() > 1 && n / unit >= 1000 {
        unit *= 1024;
        names = &names[1..];
    }
    let whole = n / unit;
    if whole >= 100 { format!("{whole} {}", names[0]) } else { format!("{whole}.{} {}", (n % unit) / (unit / 1024) * 10 / 1024, names[0]) }
}

/// `2026-12-26 20:58` from the fields of a SYSTEMTIME.
pub fn date_text([year, month, _, day, hour, minute, ..]: [u16; 8]) -> String {
    format!("{year}-{month:02}-{day:02} {hour:02}:{minute:02}")
}

/// A search as a menu shows it: not too long, and with `&` doubled, since one alone underlines the next letter.
pub fn short(text: &str) -> String {
    let mut out = String::new();
    for (n, c) in text.chars().enumerate() {
        match c {
            _ if n == 60 => {
                out.push('…');
                break;
            }
            '\t' => out.push(' '),
            '&' => out.push_str("&&"),
            _ => out.push(c),
        }
    }
    out
}

/// A name as a menu shows it: there `&` underlines the next letter, and a tab starts the shortcut.
pub fn menu_text(name: &str) -> String {
    name.replace('&', "&&")
}

/// What screen readers say for a filter button. The window draws its own text.
pub fn pill_name(i: usize, on: bool) -> String {
    if on { format!("{}, selected", FILTERS[i].0) } else { FILTERS[i].0.to_owned() }
}
