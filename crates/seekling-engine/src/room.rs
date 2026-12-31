//! Memory for documents that are unpacked at the same time. Otherwise a few made for it, one on each core, could take all there is.

use crate::pdf::{PDF_KEEPS, PDF_MAPS};
use std::sync::{Condvar, Mutex, PoisonError};
use std::time::Duration;

/// How many bytes they may need together.
pub const ROOM: usize = 1 << 30;

/// The most that unpacking makes of a byte.
const SWELL: usize = 1032;

/// What a PDF file of this size may need. Nearly all are far below. A few bytes can stand for all the codes that a font may have.
pub fn pdf_needs(size: usize) -> usize {
    size + size.saturating_mul(SWELL).min(PDF_KEEPS) + PDF_MAPS
}

/// How often whoever waits looks whether the memory is still wanted.
const LOOK: Duration = Duration::from_millis(50);

/// Memory that is lent out. Whoever asks for more than is left waits until some is given back.
#[derive(Debug)]
pub struct Room {
    all: usize,
    left: Mutex<usize>,
    more: Condvar,
}

/// Gives the memory back when it goes, however that comes about.
#[derive(Debug)]
pub struct Lent<'a>(&'a Room, usize);

impl Room {
    pub fn new(all: usize) -> Room {
        Room { all, left: Mutex::new(all), more: Condvar::new() }
    }

    /// Nothing if `need` is more than there is at all, or once the memory is no longer wanted.
    pub fn lend(&self, need: usize, wanted: impl Fn() -> bool) -> Option<Lent<'_>> {
        if need > self.all {
            return None;
        }
        let mut left = self.left.lock().unwrap_or_else(PoisonError::into_inner);
        loop {
            if !wanted() {
                return None;
            }
            if *left >= need {
                *left -= need;
                return Some(Lent(self, need));
            }
            left = self.more.wait_timeout(left, LOOK).unwrap_or_else(PoisonError::into_inner).0;
        }
    }
}

impl Drop for Lent<'_> {
    fn drop(&mut self) {
        *self.0.left.lock().unwrap_or_else(PoisonError::into_inner) += self.1;
        self.0.more.notify_all();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{MAX_PACKED, MAX_PART, PDF_MAX_FILE};
    use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};

    #[test]
    fn there_is_always_room_for_one_document_of_any_size() {
        assert!(pdf_needs(PDF_MAX_FILE) <= ROOM && MAX_PACKED + MAX_PART <= ROOM);
        assert!(pdf_needs(1000) == 1_033_000 + PDF_MAPS && pdf_needs(1_048_576) == 1_048_576 + PDF_KEEPS + PDF_MAPS);
    }

    #[test]
    fn no_more_room_is_lent_than_there_is() {
        let room = Room::new(10);
        let out = AtomicUsize::new(0);
        std::thread::scope(|s| {
            for need in [3, 7, 10, 1, 6, 4, 10, 2] {
                let (room, out) = (&room, &out);
                s.spawn(move || {
                    for _ in 0..200 {
                        let _lent = room.lend(need, || true).unwrap();
                        assert!(out.fetch_add(need, SeqCst) + need <= 10);
                        out.fetch_sub(need, SeqCst);
                    }
                });
            }
        });
        // All of it came back.
        drop(room.lend(10, || true).unwrap());
    }

    #[test]
    fn nobody_waits_for_room_that_is_not_wanted_or_can_never_come() {
        let room = Room::new(10);
        assert!(room.lend(11, || true).is_none() && room.lend(1, || false).is_none());
        let _all = room.lend(10, || true).unwrap();
        // Somebody waits, and then the search is over.
        let asked = AtomicUsize::new(0);
        assert!(room.lend(1, || asked.fetch_add(1, SeqCst) < 2).is_none());
    }
}
