//! What a search has to find on every system. The tests of the scan make these files on Windows and on Linux, each scans them
//! with its own code, and both have to find the same, in the same order.

use crate::index::Index;
use crate::text::lossy;

/// Folders end with a slash and come before what is in them. The others have this text in them.
pub const ALIKE_FILES: [(&str, &str); 16] = [
    ("Work/", ""),
    ("Work/Annual Report 2025.pdf", "no pdf"),
    ("Work/annual summary.txt", "The needle is here"),
    ("Work/budget.xlsx", "0123456789"),
    ("Work/drafts/", ""),
    ("Work/drafts/budget.xlsx", "01234567890123456789"),
    ("Work/drafts/Übersicht ДАННЫЕ.txt", "Привет, мир"),
    ("Music/", ""),
    ("Music/Song (live).MP3", "x"),
    ("Music/song.flac", "xx"),
    ("Empty/", ""),
    ("IMG_0001.png", "xxx"),
    ("IMG_0002.PNG", "xxxx"),
    ("img_12.jpeg", "xxxxx"),
    ("no extension", ""),
    ("notes.tar.gz", "xxxxxxx"),
];

/// A search, and the names it finds in the order of the names, with `|` between them.
pub const ALIKE_SEARCHES: [(&str, &str); 45] = [
    ("annual", "Annual Report 2025.pdf|annual summary.txt"),
    ("annual report", "Annual Report 2025.pdf"),
    ("\"annual s\"", "annual summary.txt"),
    ("case:annual", "annual summary.txt"),
    ("данные", "Übersicht ДАННЫЕ.txt"),
    ("übersicht", "Übersicht ДАННЫЕ.txt"),
    ("case:данные", ""),
    ("exact:SONG.flac", "song.flac"),
    ("startwith:img", "IMG_0001.png|IMG_0002.PNG|img_12.jpeg"),
    ("endwith:.gz", "notes.tar.gz"),
    ("ww:song", "Song (live).MP3|song.flac"),
    ("img_????.png", "IMG_0001.png|IMG_0002.PNG"),
    ("*.gz", "notes.tar.gz"),
    ("ext:png;jpeg", "IMG_0001.png|IMG_0002.PNG|img_12.jpeg"),
    ("ext:tar", ""),
    ("audio:", "Song (live).MP3|song.flac"),
    ("pic:", "IMG_0001.png|IMG_0002.PNG|img_12.jpeg"),
    ("zip:", "notes.tar.gz"),
    ("doc: !ext:txt", "Annual Report 2025.pdf|budget.xlsx|budget.xlsx"),
    ("song | budget", "budget.xlsx|budget.xlsx|Song (live).MP3|song.flac"),
    ("<song | img> !ext:png", "img_12.jpeg|Song (live).MP3|song.flac"),
    ("folder: drafts", "drafts"),
    ("file: drafts", ""),
    ("infolder:Work ext:xlsx", "budget.xlsx|budget.xlsx"),
    ("infolder:Work\\drafts", "budget.xlsx|Übersicht ДАННЫЕ.txt"),
    ("path:work\\drafts ext:txt", "Übersicht ДАННЫЕ.txt"),
    ("path:music\\song", "Song (live).MP3|song.flac"),
    ("empty: \"empty\"", "Empty"),
    ("len:9", "song.flac"),
    ("size:10", "budget.xlsx"),
    ("size:>=7 ext:gz;xlsx", "budget.xlsx|budget.xlsx|notes.tar.gz"),
    ("size:2..4", "IMG_0001.png|IMG_0002.PNG|song.flac"),
    ("dm:>=yesterday ext:flac", "song.flac"),
    ("dm:<2020 ext:flac", ""),
    ("dc:>=yesterday ext:flac", "song.flac"),
    ("regex:^img_\\d{2}\\.", "img_12.jpeg"),
    ("regex:\\(live\\)", "Song (live).MP3"),
    ("dupe: ext:xlsx", "budget.xlsx|budget.xlsx"),
    ("dupe: ext:png", ""),
    ("ext:png;flac;jpeg count:2", "IMG_0001.png|IMG_0002.PNG"),
    ("ext:txt content:NEEDLE", "annual summary.txt"),
    ("ext:txt content:\"привет, МИР\"", "Übersicht ДАННЫЕ.txt"),
    ("ext:txt !content:needle", "Übersicht ДАННЫЕ.txt"),
    ("\"no extension\" size:0", "no extension"),
    ("!ext:txt infolder:Work file:", "Annual Report 2025.pdf|budget.xlsx|budget.xlsx"),
];

/// The names of the rows below `top`, as `ALIKE_SEARCHES` has them.
pub fn alike_names(ix: &Index, rows: &[u32], top: &str) -> String {
    let below = rows.iter().map(|&r| r as usize).filter(|&i| ix.path(i).strip_prefix(top).is_some_and(|rest| !rest.is_empty()));
    below.map(|i| lossy(ix.name(i))).collect::<Vec<_>>().join("|")
}
