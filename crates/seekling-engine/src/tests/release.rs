use super::*;

fn newest(answer: &str) -> String {
    newer_release(answer.as_bytes(), "0.2.1").unwrap_or("-".into())
}

fn tagged(tag: &str) -> String {
    newest(&format!("{{\"tag_name\":\"{tag}\"}}"))
}

#[test]
fn only_a_newer_version_is_news() {
    assert_eq!(newest(r#"{"id":1,"tag_name":"v0.3.0","name":"x"}"#), "0.3.0");
    assert_eq!(newest(r#"{ "tag_name" : "0.2.10" }"#), "0.2.10");
    assert_eq!(tagged("v1.0.0"), "1.0.0");
    for same in ["v0.2.1", "v0.2.0", "v0.1.9"] {
        assert_eq!(tagged(same), "-", "{same}");
    }
}

#[test]
fn an_answer_that_makes_no_sense_is_no_news() {
    for tag in ["v0.3", "v0.3.0-beta", "v9.9.9.9", "v0..3", "v0.3.x", "v0.3.123456", "", "v99999999999999999999999.1.1"] {
        assert_eq!(tagged(tag), "-", "{tag}");
    }
    for a in ["", r#"{"message":"Not Found"}"#, r#"{"tag_name""#, r#"{"tag_name":"#, r#"{"tag_name":null}"#, r#"{"tag_name":"v9.9.9"#] {
        assert_eq!(newest(a), "-", "{a}");
    }
    // What somebody wrote in the notes is no key.
    assert_eq!(newest(r#"{"body":"say \"tag_name\":\"v9.9.9\""}"#), "-");
}
