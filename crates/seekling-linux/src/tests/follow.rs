//! Indexes that follow what happens in their folders.

use super::{TempDir, found, index};
use crate::follow::{Eye, read_again};
use crate::kernel::Notify;
use crate::scan::Rules;
use seekling_engine::Index;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

static GO: AtomicBool = AtomicBool::new(false);

fn watching(most: i64) -> Rules {
    Rules::new(&[], Some(Arc::new(Notify::new().unwrap())), most)
}

/// Brings the index up to date the way the window does.
fn catch_up(eye: &mut Eye, ix: &mut Index, rules: &Rules) {
    if !eye.catch() {
        return;
    }
    let mut again = eye.plan(ix);
    read_again(&mut again, rules, &GO);
    let mut news = eye.compare(ix, again);
    eye.fill(&mut news, rules, &GO);
    ix.apply(&news.changes);
    eye.tidy(ix);
}

/// After every step, whether the followed index has the same files as a new scan, and how many folders are watched.
fn followed(compacted: bool) {
    let tmp = TempDir::new();
    let top = tmp.top();
    let rules = watching(100);
    let mut eye = Eye::none();
    tmp.dir("a");
    tmp.put("a/one", "");
    let (mut ix, _) = eye.start(&[top.into()], &rules, &GO);
    let steps: [(&dyn Fn(), usize, &str); 7] = [
        (&|| tmp.put("a/two", "123"), 2, "a a/one a/two"),
        (
            &|| {
                tmp.dir("b");
                tmp.dir("b/c");
                tmp.put("b/c/deep", "");
            },
            4,
            "a a/one a/two b b/c b/c/deep",
        ),
        (&|| tmp.rename("a", "b/moved"), 4, "b b/c b/c/deep b/moved b/moved/one b/moved/two"),
        // Only a watch that moved along sees this.
        (&|| tmp.put("b/moved/three", ""), 4, "b b/c b/c/deep b/moved b/moved/one b/moved/three b/moved/two"),
        (
            &|| {
                tmp.put("b/moved/two", "12345");
                tmp.rename("b/moved/one", "b/moved/ONE");
            },
            4,
            "b b/c b/c/deep b/moved b/moved/ONE b/moved/three b/moved/two",
        ),
        (&|| tmp.remove("b/c"), 3, "b b/moved b/moved/ONE b/moved/three b/moved/two"),
        // Another folder takes the name of one that is gone.
        (
            &|| {
                tmp.rename("b/moved", "x");
                tmp.dir("b/moved");
                tmp.put("b/moved/new", "");
            },
            4,
            "b b/moved b/moved/new x x/ONE x/three x/two",
        ),
    ];
    for (step, watched, want) in steps {
        step();
        catch_up(&mut eye, &mut ix, &rules);
        // Rows get other numbers, while records and so the watches stay.
        if compacted {
            ix = ix.compact();
        }
        assert_eq!(found(&ix, top, ""), want);
        assert_eq!(found(&index(top, &[]), top, ""), want);
        assert_eq!(eye.watched(), watched, "{want}");
    }
    assert_eq!(found(&ix, top, "size:5b"), "x/two");
    assert!(!eye.lost);
}

#[test]
fn an_index_follows_what_happens_in_its_folders() {
    followed(false);
}

#[test]
fn an_index_that_was_made_anew_goes_on_following() {
    followed(true);
}

/// Many changes with a small allowance, and then a rename when it is used up to the last watch.
#[test]
fn listing_a_folder_again_takes_nothing_from_the_watch_allowance() {
    let tmp = TempDir::new();
    let top = tmp.top();
    tmp.dir("a");
    tmp.dir("b");
    let mut eye = Eye::none();
    let rules = watching(20);
    let (mut ix, _) = eye.start(&[top.into()], &rules, &GO);
    for i in 0..60 {
        tmp.put("a/f", i.to_string());
        catch_up(&mut eye, &mut ix, &rules);
    }
    for i in 0..30 {
        tmp.dir(&format!("a/n{i}"));
        catch_up(&mut eye, &mut ix, &rules);
        tmp.remove(&format!("a/n{i}"));
        if i % 2 == 0 {
            tmp.rename("b", "c")
        } else {
            tmp.rename("c", "b")
        }
        catch_up(&mut eye, &mut ix, &rules);
    }
    tmp.dir("new");
    catch_up(&mut eye, &mut ix, &rules);
    tmp.put("new/late", "");
    catch_up(&mut eye, &mut ix, &rules);
    let agreed = |eye: &Eye, ix: &Index, want: &str| {
        assert_eq!(found(ix, top, ""), want);
        assert_eq!(found(&index(top, &[]), top, ""), want);
        assert_eq!(eye.unwatched(), 0);
    };
    agreed(&eye, &ix, "a a/f b new new/late");
    // As many as there are folders now: the top one, `a`, `b`, `new` and those below `b`.
    tmp.dir("b/d");
    tmp.dir("b/d/d");
    catch_up(&mut eye, &mut ix, &rules);
    let full = Rules::new(&[], rules.notify.clone(), 6);
    tmp.rename("b", "moved");
    catch_up(&mut eye, &mut ix, &full);
    tmp.put("moved/d/d/last", "");
    catch_up(&mut eye, &mut ix, &full);
    agreed(&eye, &ix, "a a/f moved moved/d moved/d/d moved/d/d/last new new/late");
    assert_eq!(eye.watched(), 6);
}

/// Which changes to the names on the way to a root ask for a new scan, and what that scan finds.
#[test]
fn a_root_that_goes_comes_or_gets_another_name_is_scanned_again() {
    let tmp = TempDir::new();
    fs_dirs(&tmp, &["up", "up/root"]);
    let steps: [(u64, &str, &dyn Fn(), bool); 9] = [
        (
            0,
            "up up/root",
            &|| {
                tmp.put("up/root2", "");
                tmp.dir("other");
                tmp.put("up/root/in", "");
            },
            false,
        ),
        (0, "up up/root up/root/in", &|| tmp.remove("up/root"), true),
        (1, "", &|| tmp.dir("up/root"), true),
        (0, "up up/root", &|| tmp.rename("up/root", "up/away"), true),
        (1, "", &|| tmp.rename("up/away", "up/root"), true),
        // A folder further up.
        (0, "up up/root", &|| tmp.rename("up", "aside"), true),
        // It comes back one level at a time.
        (1, "", &|| tmp.dir("up"), true),
        (1, "", &|| tmp.dir("up/root"), true),
        (0, "up up/root", &|| tmp.put("up/root/last", ""), false),
    ];
    let mut eye = Eye::none();
    for (i, (refused, want, step, lost)) in steps.into_iter().enumerate() {
        let (ix, denied) = eye.look(&[tmp.at("up/root").into()], &watching(100), &GO);
        assert_eq!((denied, &found(&ix, tmp.top(), "")[..]), (refused, want), "before step {i}");
        step();
        eye.catch();
        assert_eq!(eye.lost, lost, "step {i}");
    }
}

fn fs_dirs(tmp: &TempDir, names: &[&str]) {
    for n in names {
        tmp.dir(n);
    }
}

/// With one that is missing, with too few watches, and once some are gone.
#[test]
fn only_folders_that_are_there_and_can_be_read_count_as_not_watched() {
    let tmp = TempDir::new();
    let mut eye = Eye::none();
    let rules = watching(100);
    let (_, refused) = eye.start(&[tmp.at("missing").into()], &rules, &GO);
    // It took no room from the others.
    assert_eq!((refused, eye.unwatched(), rules.room.load(Relaxed)), (1, 0, 100));
    fs_dirs(&tmp, &["a", "b", "c"]);
    let few = watching(1);
    let (mut ix, _) = eye.start(&[tmp.top().into()], &few, &GO);
    assert_eq!(eye.unwatched(), 3);
    tmp.remove("a");
    tmp.remove("b");
    catch_up(&mut eye, &mut ix, &few);
    assert_eq!(eye.unwatched(), 1);
}
