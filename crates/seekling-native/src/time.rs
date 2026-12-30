//! Queries with local dates. The index has UTC.

use crate::win32::utc_time;
pub use crate::win32::{local_time, utc_offset};
use seekling_engine::{Ask, BadQuery, Leaf, Now, Query, days_from, parse_both, utc_fields};

/// A UTC time from a local one, by the rules that held on that day, as the Modified column does it.
fn to_utc(local: u32, offset: i64) -> u32 {
    let unix = match utc_time(utc_fields(local)) {
        Some([year, month, _, day, hour, minute, second, _]) => {
            days_from(year.into(), month.into(), day.into()) * 86400 + i64::from(hour) * 3600 + i64::from(minute) * 60 + i64::from(second)
        }
        None => i64::from(local) - offset,
    };
    unix.clamp(0, u32::MAX.into()) as u32
}

/// Reads a query whose dates are local dates. `unix` is the time now.
pub fn parse(filter: &str, text: &str, unix: i64) -> Result<Query, BadQuery> {
    let offset = utc_offset();
    // Everything is read as if local time were UTC, and then the bounds are converted. Those that stand for no bound stay.
    let mut q = parse_both(filter, text, Now { unix: unix + offset, offset: 0 })?;
    let convert = |lo: &mut u32, hi: &mut u32| {
        if *lo > 1 {
            *lo = to_utc(*lo, offset);
        }
        if *hi != 0 && *hi != u32::MAX {
            *hi = to_utc(*hi, offset);
        }
    };
    for l in &mut q.leaves {
        if let Leaf::Date { lo, hi } = l {
            convert(lo, hi);
        }
    }
    for l in &mut q.late {
        if let Ask::Created { lo, hi } | Ask::Accessed { lo, hi } = &mut l.ask {
            convert(lo, hi);
        }
    }
    Ok(q)
}
