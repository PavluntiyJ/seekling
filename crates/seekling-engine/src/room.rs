//! Memory for documents that are unpacked at the same time. Otherwise a few made for it, one on each core, could take all there is.

use crate::pdf::{PDF_KEEPS, PDF_MAPS};
use std::sync::{Condvar, Mutex, PoisonError};

/// How many bytes they may need together.
pub const ROOM: usize = 1 << 30;

/// The most that unpacking makes of a byte.
const SWELL: usize = 1032;

/// What a PDF file of this size may need. Nearly all are far below. A few bytes can stand for all the codes that a font may have.
pub fn pdf_needs(size: usize) -> usize {
    size + size.saturating_mul(SWELL).min(PDF_KEEPS) + PDF_MAPS
}

/// Memory that is lent out. Whoever asks for more than is left waits until some is given back.
#[derive(Debug)]
pub struct Room {
    left: Mutex<usize>,
    more: Condvar,
}

/// Gives the memory back when it goes, however that comes about.
#[derive(Debug)]
pub struct Lent<'a>(&'a Room, usize);

impl Room {
    pub fn new(all: usize) -> Room {
        Room { left: Mutex::new(all), more: Condvar::new() }
    }

    /// `need` must not be more than there is at all.
    pub fn lend(&self, need: usize) -> Lent<'_> {
        let left = self.left.lock().unwrap_or_else(PoisonError::into_inner);
        *self.more.wait_while(left, |left| *left < need).unwrap_or_else(PoisonError::into_inner) -= need;
        Lent(self, need)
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
                        let _lent = room.lend(need);
                        assert!(out.fetch_add(need, SeqCst) + need <= 10);
                        out.fetch_sub(need, SeqCst);
                    }
                });
            }
        });
        // All of it came back.
        drop(room.lend(10));
    }
}
