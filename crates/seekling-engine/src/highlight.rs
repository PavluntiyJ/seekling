//! Which parts of the results to make bold.

use crate::query::{Leaf, Node, Query};
use crate::search::{char_len, fold_eq, last_slash};
use crate::text::{fold_text, has_wide};

/// Text to make bold, and whether its capitals count.
type Term = (Vec<u8>, bool);

/// The texts that a query looks for. Those that `!` excludes are left out.
pub fn highlight_terms(q: &Query) -> Vec<Term> {
    let mut out = Vec::new();
    collect(q, q.root, false, &mut out);
    out
}

fn collect(q: &Query, at: u32, neg: bool, out: &mut Vec<Term>) {
    if out.len() >= 32 {
        return;
    }
    let leaf = match q.nodes.get(at as usize) {
        None => return,
        Some(&Node::And(a, b)) => {
            // The name term before an ASCII `case:` only makes the search quicker: bold with any capitals it would not be.
            if !quick_scan(q, b) {
                collect(q, a, neg, out);
            }
            return collect(q, b, neg, out);
        }
        Some(&Node::Or(a, b)) => {
            collect(q, a, neg, out);
            return collect(q, b, neg, out);
        }
        Some(&Node::Not(a)) => return collect(q, a, !neg, out),
        Some(&Node::Leaf(k)) => q.leaves.get(k as usize),
    };
    let (text, exact) = match leaf {
        Some(Leaf::Name { text, .. } | Leaf::StartWith(text) | Leaf::EndWith(text) | Leaf::Exact(text)) => (&text[..], false),
        Some(Leaf::WholeWord { text, exact_case }) => (&text[..], *exact_case),
        Some(Leaf::Ends(text)) => (text.strip_suffix(&[0]).unwrap_or(text), false),
        Some(Leaf::Case(text)) => (&text[..], true),
        Some(Leaf::Path(text)) => (text.get(last_slash(text) + 1..).unwrap_or(text), false),
        _ => return,
    };
    if !neg && !text.is_empty() {
        out.push((text.to_vec(), exact));
    }
}

/// Whether node `at` is the exact half of the pair that `case:` with ASCII text becomes. Typed terms never have this place:
/// such a `case:` is a group of its own.
fn quick_scan(q: &Query, at: u32) -> bool {
    matches!(q.nodes.get(at as usize), Some(&Node::Leaf(k)) if matches!(q.leaves.get(k as usize), Some(Leaf::Case(w)) if !has_wide(w)))
}

/// The bytes of `text`, from and to, that match any term. They are in order, don't overlap, and never cut a character.
pub fn highlight_spans(text: &[u8], terms: &[Term]) -> Vec<(usize, usize)> {
    let mut spans = Vec::new();
    // For text that isn't ASCII: in lower case, and where each byte of that comes from.
    let (mut folded, mut from) = (Vec::new(), Vec::new());
    let wide = has_wide(text);
    if wide {
        let mut i = 0;
        while i < text.len() {
            let next = i + char_len(text, i);
            folded.extend(fold_text(&text[i..next]));
            from.resize(folded.len(), i);
            i = next;
        }
        from.push(text.len());
    }
    let mut find = |hay: &[u8], n: usize, hit: &dyn Fn(&[u8]) -> bool, place: &dyn Fn(usize) -> usize| {
        let mut i = 0;
        while n > 0 && i + n <= hay.len() {
            if hit(&hay[i..i + n]) {
                spans.push((place(i), place(i + n)));
                i += n;
            } else {
                i += 1;
            }
        }
    };
    for (needle, exact) in terms {
        if *exact {
            find(text, needle.len(), &|w| w == needle, &|i| i);
        } else if wide {
            find(&folded, needle.len(), &|w| w == needle, &|i| from[i]);
        } else {
            find(text, needle.len(), &|w| fold_eq(w, needle), &|i| i);
        }
    }
    spans.sort_unstable();
    spans.dedup_by(|next, last| {
        let joins = next.0 <= last.1;
        if joins {
            last.1 = last.1.max(next.1);
        }
        joins
    });
    spans
}
