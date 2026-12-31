use super::{Temp, shared_in, volume};
use crate::save::{Kind, lines, replace, table_line};
use crate::start::{Keys, Start};
use crate::tasks::{load_runs, look_for_news, save_runs};
use crate::win::*;
use seekling_engine::{RELEASE_HOST, RELEASE_PATH, digest, newer_release};
use std::io::Write;

#[test]
fn rows_are_drawn_only_while_the_list_paints() {
    assert!(draws(true));
    // The list measures a name for its tip.
    assert!(!draws(false));
}

#[test]
fn only_a_long_walk_through_the_rows_is_cut_short() {
    let since = std::time::Instant::now();
    let after = |ms| since + std::time::Duration::from_millis(ms);
    assert!(Walk { since, asked: 4000 }.too_long(after(1100)));
    assert!(!Walk { since, asked: 4000 }.too_long(after(900)));
    // The window was busy with something else, and somebody asks once how many rows there are.
    assert!(!Walk { since, asked: 1 }.too_long(after(9000)));
}

#[test]
fn starting_with_windows_is_one_value_that_can_be_taken_back() {
    // Keys of its own, never the ones Windows reads.
    let top = format!(r"Software\Seekling-test-{:016x}", digest(Temp::new().path().as_bytes(), 0));
    struct Clean<'a>(&'a str);
    impl Drop for Clean<'_> {
        fn drop(&mut self) {
            delete_registry_key(self.0);
        }
    }
    let _clean = Clean(&top);
    let (run, approved) = (format!(r"{top}\Run"), format!(r"{top}\Approved"));
    let keys = Keys { run: &run, approved: &approved };
    let start = |line: &str| Start { name: "Seekling".into(), line: line.into() };
    let s = start(r#""C:\é x\s.exe" --hidden"#);
    assert!(!s.is_on(keys));
    assert!(s.set(true, keys) && s.is_on(keys) && s.set(true, keys));
    assert!(!start(r#""D:\s.exe" --hidden"#).is_on(keys));
    // Task Manager switches it off, and the program on again.
    assert!(set_registry_bytes(&approved, "Seekling", &[3, 0, 0, 0]) && !s.is_on(keys));
    assert!(s.set(true, keys) && s.is_on(keys));
    assert!(s.set(false, keys) && !s.is_on(keys) && s.set(false, keys));
    assert!(!start(&"a".repeat(261)).set(true, keys) && start(&"a".repeat(260)).set(true, keys));
}

#[test]
fn counts_are_written_once_and_again_if_that_failed() {
    let t = Temp::new();
    let dir = t.path();
    let file = format!("{dir}\\runs.txt");
    let mut s = shared_in(&dir, vec![]);
    save_runs(&s);
    assert!(!std::path::Path::new(&file).exists());
    s.db().runs.add(r"C:\a");
    s.dir = format!("{dir}\\missing");
    save_runs(&s);
    assert!(s.db().runs.news);
    s.dir.clone_from(&dir);
    save_runs(&s);
    assert!(!s.db().runs.news);
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "1\tC:\\a\n");
    assert_eq!(load_runs(&dir).of(r"C:\a"), 1);
}

#[test]
fn a_saved_list_has_one_line_for_each_result() {
    assert_eq!(table_line(r"C:\a, b.txt", false, 12, "2026-01-02 03:04"), "\"C:\\a, b.txt\",12,2026-01-02 03:04\r\n");
    assert_eq!(table_line("C:\\a\"b", true, 7, ""), "\"C:\\a\"\"b\",,\r\n");
    let s = shared_in("", vec![volume("C:", 1, 3)]);
    let f = crate::search::search(&s, &super::asking(""), true).unwrap();
    let all = lines(&s, &f, 0, 100, Kind::Txt).unwrap();
    assert_eq!((all.lines().count(), all.starts_with("C:\r\nC:\\")), (4, true));
    let parts: String = [0, 2].map(|from| lines(&s, &f, from, 2, Kind::Txt).unwrap()).concat();
    assert_eq!(parts, all);
    // The first is the drive, a folder.
    assert!(lines(&s, &f, 0, 1, Kind::Efu).unwrap().trim_end().ends_with(",16"));
    s.db().age += 1;
    assert_eq!(lines(&s, &f, 0, 100, Kind::Txt), None);
}

#[test]
fn a_table_holds_no_formula() {
    for path in ["=1+1", "+1", "-1", "@a", "\ta", "\ra"] {
        assert_eq!(table_line(path, false, 1, ""), format!("\"'{path}\",1,\r\n"));
    }
    assert_eq!(table_line(" =a", false, 1, ""), "\"' =a\",1,\r\n");
    assert_eq!(table_line("=a\"b", false, 1, ""), "\"'=a\"\"b\",1,\r\n");
    assert_eq!(table_line(r"C:\-notes.txt", false, 1, ""), "\"C:\\-notes.txt\",1,\r\n");
}

#[test]
fn a_message_that_points_nowhere_is_left_to_windows() {
    // WM_GETMINMAXINFO, WM_DRAWITEM, WM_NOTIFY and WM_DPICHANGED.
    assert!([0x24, 0x2B, 0x4E, 0x2E0].iter().all(|&m| !is_ours(m)));
    // WM_COMMAND and WM_CONTEXTMENU keep a handle or a point there.
    assert!(is_ours(0x111) && is_ours(0x7B));
}

/// Tests connect to nothing, so this one does its work only where SEEKLING_ONLINE is set, as in CI.
#[test]
fn github_tells_an_old_version_of_a_newer_one() {
    if std::env::var_os("SEEKLING_ONLINE").is_none() {
        return;
    }
    match get("Seekling", RELEASE_HOST, RELEASE_PATH, || false) {
        Got::Page(answer) => assert!(newer_release(&answer, "0.2.0").is_some() && newer_release(&answer, "99999.0.0").is_none()),
        // Whoever shares an address with many others may be told to come back later.
        Got::Refused(403 | 429) => {}
        other => panic!("{other:?}"),
    }
}

#[test]
fn only_another_page_of_the_same_server_is_followed() {
    let to = |place| moved_to(place, "api.x.org");
    assert_eq!([to("https://api.x.org/a?b"), to("https://API.x.org/"), to("/a")], [Some("/a?b"), Some("/"), Some("/a")]);
    for place in [
        "",
        "a",
        "//y.org/a",
        "http://api.x.org/a",
        "https://api.x.org",
        "https://api.x.org.y.org/a",
        "https://api.x.org@y.org/a",
        "https://api.x.org:444/a",
        "https://é/a",
        "/\\y.org/a",
    ] {
        assert_eq!(to(place), None, "{place}");
    }
}

#[test]
fn github_is_asked_once_a_day_whatever_it_answers() {
    let s = shared_in("", vec![]);
    let asked = std::cell::Cell::new(0);
    let look = |day, got: Got| {
        look_for_news(&s, day, || {
            asked.set(asked.get() + 1);
            // The day is written down before anybody is asked, unless there is none to come back to.
            assert_eq!(s.mail().checked, day);
            got
        });
        asked.get()
    };
    assert_eq!(look(9, Got::Failed), 0);
    s.mail().updates = true;
    assert_eq!([look(9, Got::Failed), look(9, Got::Failed), look(10, Got::Refused(403)), look(10, Got::Failed)], [1, 1, 2, 2]);
    // Without a network nobody was asked.
    assert_eq!([look(11, Got::Unreached), look(11, Got::Unreached)], [3, 4]);
    let page = Got::Page(b"{\"tag_name\":\"v99999.0.0\"}".to_vec());
    assert_eq!([look(11, page), look(11, Got::Failed)], [5, 5]);
    let m = s.mail();
    assert_eq!((m.checked, &*m.newer), (11, "99999.0.0"));
}

#[test]
fn an_older_list_stays_until_the_new_one_is_whole() {
    let t = Temp::new();
    let path = format!("{}\\a.csv", t.path());
    std::fs::write(&path, "old").unwrap();
    let there = || (std::fs::read_to_string(&path).unwrap(), std::fs::read_dir(t.path()).unwrap().count());
    assert!(!replace(&path, |f| f.write_all(b"half").map(|()| false)).unwrap());
    assert!(replace(&path, |_| Err(std::io::Error::other("full"))).is_err());
    assert_eq!(there(), ("old".into(), 1));
    assert!(replace(&path, |f| f.write_all(b"new").map(|()| true)).unwrap());
    assert_eq!(there(), ("new".into(), 1));
}
