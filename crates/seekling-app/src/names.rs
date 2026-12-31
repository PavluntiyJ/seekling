//! Names and paths: what may be opened, renamed and deleted. No Windows calls.

use crate::settings::drive_of;
use seekling_engine::lower;

/// Splits a path into its folder and its last part.
pub fn split_path(path: &str) -> (&str, &str) {
    match path.rfind('\\') {
        Some(i) => (&path[..if i == 2 { 3 } else { i }], &path[i + 1..]),
        None => ("", path),
    }
}

/// The lower-case extension without its dot, or nothing.
pub fn ext_of(name: &str) -> String {
    match name.rfind('.') {
        Some(i) if i > 0 && name.len() - i <= 17 => lower(&name[i + 1..]),
        _ => String::new(),
    }
}

/// Whether Windows takes a name such as `con`, `COM1.log` or `nul .x` for a device. The raised digits count too.
fn device_name(name: &str) -> bool {
    let stem = lower(name.split('.').next().unwrap_or_default().trim_ascii_end());
    let numbered = stem.strip_prefix("com").or_else(|| stem.strip_prefix("lpt"));
    ["con", "prn", "aux", "nul", "conin$", "conout$"].contains(&stem.as_str())
        || numbered.is_some_and(|n| ["¹", "²", "³"].contains(&n) || matches!(n.as_bytes(), [b'0'..=b'9']))
}

/// Whether Windows takes every part after `C:\` as it is written: none empty, none ending in a dot or a space, the last not the
/// bare name of a device, and none holding `/`, `:`, a wildcard or another character that no name on Windows has. Windows would read those as something else: another
/// folder, a stream of the file, a device, or, for `a.exe.`, the file `a.exe` beside it. To Windows 11 `aux.c` and the folder in
/// `C:\aux\a.txt` are like any other, so they can be opened.
pub fn plain_parts(path: &str, top: usize) -> bool {
    let Some(rest) = path.get(top..).filter(|r| !r.is_empty()) else { return path.len() <= top };
    // This covers `.` and `..` too.
    let plain = |p: &str| !p.is_empty() && !p.ends_with(['.', ' ']) && !p.bytes().any(|c| c < 32 || br#"/:*?"<>|"#.contains(&c));
    let last = split_path(rest).1;
    rest.split('\\').all(plain) && (last.contains('.') || !device_name(last))
}

/// Whether a path from the file list `source` leads to a server other than by the folder the list is in, or by the drive letter it
/// is on. `far` has the letters that stand for servers. Nothing asks that server by itself: Windows would sign in to it as the
/// user, whoever wrote the list.
pub fn elsewhere(path: &str, source: &str, far: u32) -> bool {
    if source.is_empty() {
        return false;
    }
    if path.starts_with(r"\\") {
        return !lower(path).starts_with(&format!("{}\\", lower(split_path(source).0)));
    }
    let Some(c) = drive_of(path) else { return false };
    far >> c & 1 != 0 && drive_of(source) != Some(c)
}

/// The path to hand to Windows for a result, or nothing if it isn't a full path on a drive or in one of `shares`. Anything else,
/// such as a bare `cmd.exe` or a server that nobody chose, can only come from a file that was tampered with.
pub fn openable(path: &str, shares: &[String]) -> Option<String> {
    if path.starts_with(r"\\") {
        // Small letters can take more bytes than capitals, so all of it is looked at in small ones.
        let low = lower(path);
        let within = |top: &String| {
            let top = lower(top);
            low.strip_prefix(&top).is_some_and(|rest| rest.is_empty() || (rest.len() > 1 && rest.starts_with('\\') && plain_parts(rest, 1)))
        };
        return shares.iter().any(within).then(|| path.to_owned());
    }
    drive_of(path)?;
    match path.as_bytes()[2..] {
        [] => Some(format!("{path}\\")),
        [b'\\', ..] if plain_parts(path, 3) => Some(path.to_owned()),
        _ => None,
    }
}

/// What is wrong with a name that somebody typed for a file or folder, or nothing. Windows itself would drop a dot or a space at
/// the end without a word, and takes `con` or `nul.txt` for a device.
pub fn bad_name(name: &str) -> Option<&'static str> {
    if name.is_empty() {
        Some("A name can't be empty.")
    } else if name.encode_utf16().count() > 255 {
        Some("That name is too long.")
    } else if name.bytes().any(|c| c < 32 || br#"\/:*?"<>|"#.contains(&c)) {
        Some(r#"A name can't contain any of these: \ / : * ? " < > |"#)
    } else if name.ends_with(['.', ' ']) {
        Some("A name can't end in a dot or a space.")
    } else if device_name(name.trim_ascii()) {
        Some("Windows keeps that name for a device.")
    } else {
        None
    }
}

/// A name or path as it is shown. Some characters turn around the order of the letters, so that `a\u{202E}fdp.exe` would look like
/// `aexe.pdf`, and others break the line. They show as a box.
pub fn shown(text: &str) -> String {
    let odd = |c: char| c.is_control() || matches!(c, '\u{2028}' | '\u{2029}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}');
    text.chars().map(|c| if odd(c) { '\u{FFFD}' } else { c }).collect()
}

/// Where a renamed file ends up. Nothing for a drive, or a path that isn't a full one on a drive.
pub fn renamed_path(path: &str, name: &str) -> Option<String> {
    let folder = split_path(path).0;
    // On a server the first two parts are its name and the share.
    let far = path.starts_with(r"\\") && folder.len() > 3 && folder[2..].contains('\\');
    let near = path.len() > 3 && path.as_bytes()[1..3] == *b":\\";
    (far || near).then(|| if folder.len() == 3 { format!("{folder}{name}") } else { format!("{folder}\\{name}") })
}

/// How much of a name is selected when renaming starts: all but the extension, in UTF-16 units.
pub fn stem_units(name: &str, dir: bool) -> usize {
    let stem = match name.rfind('.') {
        Some(i) if i > 0 && !dir => &name[..i],
        _ => name,
    };
    stem.encode_utf16().count()
}

/// A CF_HDROP block: where the paths start, that they are UTF-16, and the paths, each with a zero and one more at the end.
pub fn drop_files(paths: &[String]) -> Vec<u8> {
    let mut b = vec![0; 20];
    b[0] = 20;
    b[16] = 1;
    for p in paths {
        b.extend(text_bytes(p));
    }
    b.extend([0, 0]);
    b
}

/// Text for the clipboard or the registry: UTF-16 with a zero at the end.
pub fn text_bytes(s: &str) -> Vec<u8> {
    s.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect()
}

/// The paths that are in no other one of them: whoever deletes or moves a folder has dealt with what is in it.
pub fn outermost(paths: &[String]) -> Vec<String> {
    let mut all: Vec<(String, &String)> = paths.iter().map(|p| (lower(p), p)).collect();
    // A folder sorts before everything in it.
    all.sort();
    let mut out: Vec<(String, &String)> = Vec::new();
    for p in all {
        let inside = |up: &(String, &String)| p.0.strip_prefix(&up.0).is_some_and(|rest| rest.is_empty() || rest.starts_with('\\'));
        if !out.iter().any(inside) {
            out.push(p);
        }
    }
    out.into_iter().map(|p| p.1.clone()).collect()
}

/// The command that starts the program with Windows. A copy with a data folder of its own keeps using that.
pub fn start_line(exe: &str, data: Option<&str>) -> String {
    let mut line = format!("\"{exe}\" --hidden");
    if let Some(d) = data {
        // A backslash right before a quote would make the quote part of the path.
        line += &format!(" --data \"{d}{}\"", if d.ends_with('\\') { "\\" } else { "" });
    }
    line
}

/// What tells data folders apart. Capitals and a closing backslash don't.
pub fn folder_key(path: &str) -> String {
    lower(path.trim_end_matches('\\'))
}
