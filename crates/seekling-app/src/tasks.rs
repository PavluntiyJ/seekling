//! Small jobs in the background: the dates that the index doesn't have, the counts of opened files, and the look for a newer version.

use crate::names::elsewhere;
use crate::shared::*;
use crate::text::{NAME, VERSION};
use crate::win::{Got, get};
use seekling_engine::{RELEASE_HOST, RELEASE_PATH, Runs, newer_release, release_due};
use seekling_native::{far_letters, file_times, utc_offset, write_whole};
use std::fs;
use std::io::Result;
use std::time::{SystemTime, UNIX_EPOCH};

pub fn load_settings(dir: &str) -> String {
    fs::read(format!("{dir}\\settings.ini")).map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default()
}
pub fn save_settings(dir: &str, text: &str) -> Result<()> {
    write_whole(&format!("{dir}\\settings.ini"), text.as_bytes())
}

/// How often files were opened is in `runs.txt` in the data folder, and nowhere else.
fn runs_file(dir: &str) -> String {
    format!("{dir}\\runs.txt")
}

pub fn load_runs(dir: &str) -> Runs {
    Runs::parse(&fs::read(runs_file(dir)).map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default(), false)
}

/// Writes the counts to the disk if there is news. If that fails, it is tried again with the next one.
pub fn save_runs(s: &Shared) {
    let text = {
        let mut d = s.db();
        std::mem::take(&mut d.runs.news).then(|| d.runs.text())
    };
    if text.is_some_and(|t| write_whole(&runs_file(&s.dir), t.as_bytes()).is_err()) {
        s.db().runs.news = true;
    }
}

/// Finds the dates of rows on screen until told to quit, and saves the counts of opened files.
pub fn dater(s: &Shared) {
    loop {
        s.wires.dates.wait(u32::MAX);
        save_runs(s);
        let (rows, quit) = {
            let mut m = s.mail();
            (std::mem::take(&mut m.undated), m.quit)
        };
        if quit {
            return;
        }
        let far = far_letters();
        let mut found = Vec::new();
        for r in rows {
            // Those of an older screenful are no use to anybody.
            let old = {
                let m = s.mail();
                m.quit || m.undated.first().is_some_and(|u| u.screen != r.screen)
            };
            if old {
                break;
            }
            if !elsewhere(&r.path, &r.source, far)
                && let Some(dates) = file_times(&r.path)
            {
                found.push(Dated { screen: r.screen, item: r.item, dates });
            }
        }
        if !found.is_empty() {
            s.mail().dated.append(&mut found);
            s.post(M_DATES);
        }
    }
}

/// Asks once, if this is the time for it. The day counts as done before anybody is asked, whatever comes back, and that is written down. Only
/// if the server's address could not be found it doesn't.
pub fn look_for_news(s: &Shared, today: u64, ask: impl FnOnce() -> Got) {
    let before = {
        let mut m = s.mail();
        if !release_due(m.updates, m.checked, today) {
            return;
        }
        std::mem::replace(&mut m.checked, today)
    };
    s.post(M_NEWS);
    let got = ask();
    let mut m = s.mail();
    // It may have been switched off meanwhile, or off and on again.
    if m.updates && m.checked == today {
        match got {
            Got::Page(answer) => m.newer = newer_release(&answer, VERSION).unwrap_or_default(),
            Got::Unreached => m.checked = before,
            Got::Refused(_) | Got::Failed => {}
        }
    }
    drop(m);
    s.post(M_NEWS);
}

/// Looks for a newer version when it is time to, until told to quit: at most once a day, and only if the user said yes. It reads one public
/// page of GitHub, sends nothing about the user or the computer, and neither downloads nor installs anything. Without a network it is tried
/// again an hour later.
pub fn updater(s: &Shared) {
    loop {
        let (quit, on) = {
            let m = s.mail();
            (m.quit, m.updates)
        };
        if quit {
            return;
        }
        let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |t| t.as_secs() as i64);
        look_for_news(s, ((now + utc_offset()) / 86_400) as u64, || get(NAME, RELEASE_HOST, RELEASE_PATH, || s.mail().quit));
        s.wires.news.wait(if on { 3_600_000 } else { u32::MAX });
    }
}
