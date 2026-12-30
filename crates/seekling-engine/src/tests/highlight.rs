use super::*;
use crate::text::fold_text;

#[test]
fn highlight_spans_find_ascii_unicode_case_sensitive_and_merged_overlaps() {
    let any = |t: &str| (fold_text(t.as_bytes()), false);
    assert_eq!(highlight_spans(b"Report_Final.pdf", &[any("rep"), any("port"), any("pdf")]), [(0, 6), (13, 16)]);
    assert_eq!(highlight_spans(b"abABab", &[(b"AB".to_vec(), true)]), [(2, 4)]);
    let name = "Отчёт_Привет.docx";
    let spans = highlight_spans(name.as_bytes(), &[any("привет")]);
    assert!(spans.len() == 1 && &name[spans[0].0..spans[0].1] == "Привет");
    assert!(highlight_spans(b"", &[any("a")]).is_empty());
    assert!(highlight_spans(b"abc", &[]).is_empty());
}

#[test]
fn highlight_terms_skip_negated_branches() {
    let terms = highlight_terms(&parse("foo !bar <baz | qux>", ZERO).unwrap());
    let has = |t: &str| terms.iter().any(|x| x.0 == t.as_bytes());
    assert!(has("foo") && has("baz") && has("qux") && !has("bar"));
}

/// The bold parts of a name after a search.
fn bold(query: &str, name: &str) -> Vec<(usize, usize)> {
    highlight_spans(name.as_bytes(), &highlight_terms(&parse(query, ZERO).unwrap()))
}

#[test]
fn case_makes_bold_only_what_has_its_capitals() {
    let name = "README_readme.txt";
    assert_eq!(bold("case:README", name), [(0, 6)]);
    assert_eq!(bold("case:readme", name), [(7, 13)]);
    // Terms without `case:` still take any capitals, wherever they stand.
    for q in ["readme case:README", "case:README readme", "<case:README> <readme | zz>"] {
        assert_eq!(bold(q, name), [(0, 6), (7, 13)], "{q}");
    }
    assert_eq!(bold("txt case:README", name), [(0, 6), (14, 17)]);
    assert_eq!(bold("case:README | case:txt", name), [(0, 6), (14, 17)]);
    assert!(bold("!case:README", name).is_empty());
    // Beyond ASCII `case:` is a term of its own, and what comes before it stays.
    assert_eq!(bold("éa case:Éb", "éa Éb"), [(0, 3), (4, 7)]);
}
