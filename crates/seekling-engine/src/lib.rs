//! The engine of Seekling: the index of a volume, its file format, the query language, the search, the text of documents and
//! the decoders for what NTFS hands out. It makes no calls to the system, so it is the same on Windows and Linux.
//!
//! It is a port of `src/engine`, which is written in Blood. Index files of both can be read by the other.

// Row numbers and offsets out of files are checked as 64-bit numbers and then used as `usize`.
const _: () = assert!(usize::BITS == 64, "Seekling needs a 64-bit system");

mod alike;
pub mod bench;
mod content;
mod digest;
mod document;
mod file;
mod filelist;
mod flate;
mod follow;
mod guard;
mod hide;
mod highlight;
mod index;
pub mod ntfs;
mod opened;
mod own;
mod pdf;
mod query;
mod release;
mod runs;
mod search;
mod search_fast;
mod simd;
mod text;

#[cfg(test)]
mod tests;

pub use alike::*;
pub use content::*;
pub use digest::digest;
pub use document::*;
pub use file::*;
pub use filelist::{EFU_HEADER, EFU_MAX_FILE, efu_line, is_efu, read_efu};
pub use follow::{ADDED, Event, Fact, NEW_NAME, OLD_NAME, REMOVED, Trace, reported, trace};
pub use hide::{Hide, is_hidden, leave_hidden};
pub use highlight::{highlight_spans, highlight_terms};
pub use index::*;
pub use opened::{MAX_RUNS, Runs};
pub use own::{MAX_OWN, definition, expand, set_own};
pub use pdf::{PDF_MAX_FILE, PdfText, is_pdf, pdf_text};
pub use query::*;
pub use release::*;
pub use runs::{asks_runs, by_runs};
pub use search::*;
pub use text::{fold_text, lower};
