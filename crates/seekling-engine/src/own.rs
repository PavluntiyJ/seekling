//! Filters of the user's own: a word, and the search it stands for.

use crate::query::is_word;
use crate::text::{fold, lower};

pub const MAX_OWN: usize = 50;

fn word_byte(c: u8) -> bool {
    matches!(c, b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_')
}

/// The filter that a text such as `work:=path:projects !ext:tmp` describes. Words the program knows itself can't be used.
/// Nothing after `:=` takes the filter away.
pub fn definition(text: &str) -> Option<(String, String)> {
    let (name, search) = text.split_once(":=")?;
    let name = lower(name.trim_ascii());
    let fits = (2..=20).contains(&name.len()) && name.bytes().all(word_byte) && !is_word(&format!("{name}:"));
    fits.then(|| (name, search.trim_ascii().to_owned()))
}

/// Adds or changes a filter, or takes it away if its search is empty.
pub fn set_own(own: &mut Vec<(String, String)>, name: &str, query: &str) {
    own.retain(|f| f.0 != name);
    if !query.is_empty() && own.len() < MAX_OWN {
        own.push((name.to_owned(), query.to_owned()));
    }
}

/// Whether a search is one term, which needs no group around it. Some can't be in one after a `!`.
fn is_single(search: &str) -> bool {
    let mut quoted = false;
    search.bytes().all(|c| {
        quoted ^= c == b'"';
        quoted || !matches!(c, b' ' | b'\t' | b'|' | b'<' | b'>' | b'!')
    })
}

/// The words after which `|` and `!` belong to the term.
const WHOLE: [&str; 2] = ["regex:", "filelist:"];

/// Puts the searches in the place of the filter words. Words inside a filter's search stay as they are, so nothing goes in
/// circles.
pub fn expand(text: &str, own: &[(String, String)]) -> String {
    let mut out = String::new();
    let mut quoted = false;
    // Whether a term can start here.
    let mut fresh = true;
    // Whether this is inside such a term, and how many groups are open.
    let (mut whole, mut groups) = (false, 0usize);
    let (mut i, mut from) = (0, 0);
    let b = text.as_bytes();
    while i < b.len() {
        if fresh && !quoted {
            let n = i + b[i..].iter().take_while(|&&c| word_byte(fold(c))).count();
            if n > i
                && b.get(n) == Some(&b':')
                && let Some(f) = own.iter().find(|f| f.0.eq_ignore_ascii_case(&text[i..n]))
            {
                out.push_str(&text[from..i]);
                out.push_str(&if is_single(&f.1) { format!("{} ", f.1) } else { format!("<{}> ", f.1) });
                from = n + 1;
                i = from;
                continue;
            }
            whole = WHOLE.iter().any(|w| b[i..].get(..w.len()).is_some_and(|s| s.eq_ignore_ascii_case(w.as_bytes())));
            groups += usize::from(b[i] == b'<');
        }
        quoted ^= b[i] == b'"';
        if !quoted {
            if b[i] == b'>' && groups > 0 {
                groups -= 1;
                whole = false;
            }
            whole &= !matches!(b[i], b' ' | b'\t');
        }
        fresh = !whole && matches!(b[i], b' ' | b'\t' | b'!' | b'<' | b'|');
        i += 1;
    }
    out.push_str(&text[from..]);
    out
}
