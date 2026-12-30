use super::*;

#[test]
fn filters_of_ones_own() {
    let is = |text: &str, name: &str, query: &str| assert_eq!(definition(text), Some((name.into(), query.into())));
    is("Work:= path:src !tmp ", "work", "path:src !tmp");
    is("work:=", "work", "");
    // Words that mean something already, names that are none, and no name.
    for bad in ["size:=1", "Content:=x", "video:=x", "c:=x", "a b:=x", ":=x", "work", "work:x", "a.b:=c", "abcdefghijklmnopqrstu:=x"] {
        assert_eq!(definition(bad), None, "{bad}");
    }
    let mut own = Vec::new();
    set_own(&mut own, "work", "a|b");
    set_own(&mut own, "loop", "loop: work:");
    set_own(&mut own, "work", "c|d");
    assert!(own.len() == 2 && own[1] == ("work".into(), "c|d".into()));
    for (text, want) in [
        ("x work: y", "x <c|d>  y"),
        ("WORK:", "<c|d> "),
        ("!work:", "!<c|d> "),
        ("work:foo", "<c|d> foo"),
        ("network: \"work: work:\" awork:", "network: \"work: work:\" awork:"),
        ("loop:", "<loop: work:> "),
        ("work:work:", "<c|d> <c|d> "),
        ("é work:", "é <c|d> "),
        ("", ""),
    ] {
        assert_eq!(expand(text, &own), want);
    }
    assert_eq!(expand("work:", &[]), "work:");
    set_own(&mut own, "work", "");
    assert_eq!(own.len(), 1);
    for i in 0..100 {
        set_own(&mut own, &format!("f{i}"), "x");
    }
    assert_eq!(own.len(), MAX_OWN);
}
