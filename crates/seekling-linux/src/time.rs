//! Queries with local dates and with `/` in paths. The index has UTC and `\`.

use crate::kernel::zone_offset;
use seekling_engine::{Ask, BadQuery, Leaf, Now, Query, parse_both, unmarked};
use std::time::{SystemTime, UNIX_EPOCH};

/// Seconds since 1970 for a local time that is written as if it were UTC, by the rules that held on that day.
pub(crate) fn to_utc(local: u32) -> u32 {
    let at = i64::from(local);
    let guess = at - zone_offset(at);
    // The clock may have changed between the guess and the time itself.
    (at - zone_offset(guess)).clamp(0, u32::MAX.into()) as u32
}

/// The same text with the separator that the index uses.
pub(crate) fn turned(t: &[u8]) -> Vec<u8> {
    t.iter().map(|&c| if c == b'/' { b'\\' } else { c }).collect()
}

/// Reads a query that has to pass a filter as well. Dates are local, and a term with `/` in it is about the path, as one with
/// `\` always is.
pub fn parse(filter: &str, text: &str) -> Result<Query, BadQuery> {
    let unix = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |t| t.as_secs() as i64);
    // Everything is read as if local time were UTC, and then the bounds are converted. Those that stand for no bound stay.
    let mut q = parse_both(filter, text, Now { unix: unix + zone_offset(unix), offset: 0 })?;
    let convert = |lo: &mut u32, hi: &mut u32| {
        if *lo > 1 {
            *lo = to_utc(*lo);
        }
        if *hi != 0 && *hi != u32::MAX {
            *hi = to_utc(*hi);
        }
    };
    for l in &mut q.leaves {
        match l {
            Leaf::Date { lo, hi } => convert(lo, hi),
            // No name can hold a slash.
            Leaf::Name { text: t, .. } | Leaf::Wild(t) if t.contains(&b'/') => *l = Leaf::Path(turned(&unmarked(t))),
            // `*` was taken off the front and a zero put at the end.
            Leaf::Ends(t) if t.contains(&b'/') => *l = Leaf::Path([b"*", &turned(&t[..t.len() - 1])[..]].concat()),
            _ => {}
        }
    }
    for l in &mut q.late {
        if let Ask::Created { lo, hi } | Ask::Accessed { lo, hi } = &mut l.ask {
            convert(lo, hi);
        }
    }
    Ok(q)
}
