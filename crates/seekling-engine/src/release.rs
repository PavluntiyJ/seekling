//! Which version of the program is the newest: reading GitHub's answer, without any network calls. The answer is not trusted,
//! so only three numbers are taken out of it.

use crate::text::lossy;

/// Where GitHub describes the newest release, in two parts, and the page that people download it from.
pub const RELEASE_HOST: &str = "api.github.com";
pub const RELEASE_PATH: &str = "/repos/PavluntiyJ/seekling/releases/latest";
pub const RELEASE_PAGE: &str = "https://github.com/PavluntiyJ/seekling/releases/latest";

/// The numbers of a version such as `0.3.0` or `v0.3.0`. Nothing for anything else, previews among them.
fn numbers(text: &str) -> Option<[u32; 3]> {
    let parts: Vec<&str> = text.strip_prefix('v').unwrap_or(text).split('.').collect();
    let mut out = [0; 3];
    if parts.len() != 3 {
        return None;
    }
    for (n, p) in out.iter_mut().zip(parts) {
        if p.len() > 5 || !p.bytes().all(|c| c.is_ascii_digit()) {
            return None;
        }
        *n = p.parse().ok()?;
    }
    Some(out)
}

/// Whether it is time to look: switched on, and not done yet today. A clock that was set back counts as another day.
pub fn release_due(on: bool, checked: u64, today: u64) -> bool {
    on && checked != today
}

/// The newest version that GitHub's answer names, if that is newer than `current`.
pub fn newer_release(answer: &[u8], current: &str) -> Option<String> {
    let text = lossy(answer);
    // Quotes inside the text of a release have a backslash before them, so this is found only as a key.
    let (_, rest) = text.split_once("\"tag_name\"")?;
    let (tag, _) = rest.trim_start_matches([' ', ':']).strip_prefix('"')?.split_once('"')?;
    let there = numbers(tag)?;
    let [a, b, c] = there;
    (there > numbers(current)?).then(|| format!("{a}.{b}.{c}"))
}
