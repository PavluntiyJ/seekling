# Architecture

```
Seekling.exe (seekling-app)             sf.exe (seekling-cli)
  window thread   search thread   index threads (journal drives, other drives)
        \              |              /
          Db: one index per drive, behind a mutex
                       |
  seekling-native: volumes, folder scan, change journal     seekling-engine: index, query, search, file
```

The programs are written in Rust; each part is a package under `crates`. The engine makes no calls to the system at all. `seekling-native` and `seekling-app` hold the Win32 calls, each
in a few modules that may use `unsafe`. Up to version 0.2.1 Seekling was written in Blood. Index files, settings and counts of that time are read as they are.

## Index

One volume is a set of columns: names in one blob with a zero byte after each, and per row the name offset, parent row,
record number, sequence number, size, date and flags, plus the row numbers in name order. That is about 60 bytes a file.
Paths are not stored; they are put together by following parents. A renamed folder therefore changes one row and one pass over the parent column.

Rows found at build time are sorted by NTFS record number, so finding a record is a binary search without another table. Later rows go to the end and a small
map finds them. Removed rows are marked and dropped the next time the index is saved. While the program runs, an index is made anew and saved
once the added rows have used half of the spare room, or seven eighths while the window is visible, since that loses the selection.

Every row that isn't marked hangs from the root through folders. Building, loading and updating all keep to this: files whose folder is unknown are left out, and
what is in a deleted folder goes with it. In a batch of changes deletions come first and only the last change to a record counts, because NTFS
gives the numbers of deleted files to new ones at once. The sequence number tells the two apart. A change that would put a folder below itself waits for
the one that takes its new parent out of it. If that is not in the batch, the folder stays where it was until it is heard of again.

## Search

Rows are tested in chunks of 16,384 on all cores, each chunk filling its part of a bit set. Plain text and `*.ext` scan the name blob 32 bytes at a time with
AVX2, looking for the first and last letter together. That scan knows only ASCII capitals, so names with one of the two
other letters whose lower case is ASCII (U+0130 and U+212A) are looked at again. `path:` first answers the question for every folder, so each file only looks at its folder's answer.
Matches are then read off in name order. Other orders sort only the matches.

Every search has a number. Typing raises a shared counter, and a search that is no longer the newest stops at its next chunk.

## Getting and keeping the data

The first index is a parallel folder scan, level by level. Two findings shaped it:

- `FileIdExtdDirectoryInfo` and not `FileIdBothDirectoryInfo`. The latter also fetches 8.3 names, and that took 27 seconds for the 39,000 files of
  `WinSxS\Manifests`, out of 32 for the drive.
- Windows can show one folder at two levels of its own path (seen with packaged apps' data), so a folder record is entered only once. Without
  record numbers, folders are told apart by the volume and id of the opened handle, since names that differ only in case can open one folder.

- Every folder opened for the first time below `ProgramData\Microsoft\Windows\Containers\Layers` left up to one handle open in the System process (0.5 to 0.7 a folder,
  measured on 2026-12-28 on Windows 11 build 26300), whatever program opened it and even if only for its attributes. One scan with 0.1.2 left 67,000 and about 290 MB of kernel memory; another, soon after others, 11,000 and about 50 MB. Three scans that stayed out left none.
  The driver behind it is probably `wcifs`, going by the pool tags; that is not proven. So the scan lists that folder but does not enter it. See [Container layers](#container-layers).

The journal position is taken before the scan, so changes during it are replayed. The unprivileged journal call returns records with file and parent numbers but
**no names**. So records are reduced to a list of touched files, and each is opened by number to get its current names, size and date. Only the final state
counts, which makes replay safe to repeat.

An index is rebuilt when the journal's id changed, when it no longer reaches back to the saved position, or when the file is damaged. Meanwhile the old one stays searchable.

Drives without a journal have their own thread, so that a long scan never holds up journal updates. A drive that loses its journal is handed over to it.

### Container layers

The leak below `Containers\Layers` is not Seekling's own: any program that walks the folder sets it off. It was recorded on 2026-12-28 on a desktop PC with 32 GB of
memory and Windows 11 build 26300, with a sample every 30 seconds. "Files held" are the live objects with the pool tag of `wcifs`.

| When | What ran | Files held | Kernel memory |
|---|---|---|---|
| 11:54 to 16:18 | this project's tests, Seekling, a game | 610 in every sample | 1.0 to 2.0 GB |
| 16:18 to 16:20 | a coding agent adding up the size of `C:\ProgramData` | 610 to 88,000 | 1.8 to 2.8 GB |
| 16:21 to 16:22 | the same for `ProgramData\Microsoft` | 99,000 to 269,000 | 2.9 to 3.4 GB |
| 16:22 to 16:24 | the same for the `Windows` folder in it, then for `Containers` | 269,000 to 540,000 | 3.4 to 4.4 GB |
| 16:24 to 18:19 | other work, Seekling too; that agent had finished | 540,200 in every sample | 3.7 to 5.2 GB |

The agent used plain PowerShell listings. Its commands and the growth match to within a sample, and nothing was given back in the two hours after they ended.

What this does not show: other programs ran at the same time, so it is a match in time and not an isolated experiment. It was not repeated on purpose, as each run costs
memory until a restart. Part of the kernel memory belongs to other caches, which grow and shrink. Other builds of Windows were not tried.

A machine is affected if the handle count of the System process, `(Get-Process -Id 4).HandleCount`, keeps climbing. It was about 6,000 before and 546,000 after.

### Drives without a journal

Those that Windows can read by itself (ReFS, FAT, FAT32, exFAT) are scanned when there is no usable saved index (none, a damaged one, or one of another
drive), when the user presses F5, and when the user rebuilds the index. Nothing else scans a whole drive: a saved index is loaded whatever its age, and there is no timer. A drive that loses its journal is scanned
once more, because its index has a place in a journal that is gone, and then follows the same rule.

Up to 0.1.1 they were scanned every 30 minutes. That turned out to be expensive with WinBtrfs (btrfs.sys 1.9.0, Windows 11 build 26300): each full pass over a
drive with 2.3 million files leaves about 220,000 more file system filter contexts in the kernel (pool tags `FMsl` and `FIcs`, with `FMfn`), about 250 MB. They
stay after the program ends, until Windows restarts. A pass seconds after another adds nothing. It looks as if the driver doesn't free
the contexts when it drops its cache, but that has not been proven with a debugger. The scan closes every folder it opens, so scanning less often is the only remedy here.
Plain listings by other programs cost the same, about one context and 1 KB a folder. So drives with any other file system are experimental: they
are off until ticked under "Indexed drives", and are never scanned without a yes to a question. Ticking one asks, and scans it once if it has no saved index; F5 and
a rebuild ask each time, and "No" goes on with the other drives. The index file of a drive that is switched off stays, so ticking it again needs no scan.

### Watching them

While the program runs, `ReadDirectoryChangesW` reports what happens on such a drive (`watch.rs` in `seekling-native`). Windows writes into the 1 MB buffer on its own, so that memory
is freed only after the call was cancelled and Windows said it is done with it. The reports are taken as hints (`follow.rs` in the engine): each path is looked up on the disk once, outside the lock, and only what is
there counts. Folders that moved are the exception, since nothing is said about what is in them; their row is hung elsewhere. A folder that is new is listed by itself.
A random test compares the result with a fresh scan.

When the buffer overflows, a note asks for F5. When the watch of a drive in this computer ends with an error, it stays off until the user scans the drive again. Neither starts a scan or a retry.
Drives on USB, FireWire and card readers are not watched, because an open handle keeps them from being ejected. For those the program tells the index at least what it did itself.

## Window

Plain Win32: a native title bar, edit box, owner-drawn buttons and a virtual list view that asks for each visible cell.

A UI toolkit, the one of Blood, was tried first. A trivial window with it used 122 MB of memory and took 675 ms to appear, against goals of 75 MB per million files and 500 ms. It
also delivered no right-clicks. The Win32 window appears in about 50 ms.

Mica is used for the title bar only. GDI text over Mica loses its opacity, so the rest is drawn in matching solid colours.

There is one instance per data folder, held by a named mutex until everything is saved. At log-off Windows may end the process as soon as
`WM_ENDSESSION` is answered, so the window procedure saves the settings and waits up to four seconds for the indexes before it answers.

Windows can call the window procedure again while it is running. `Look`, a plain copyable struct with handles and colours, is copied out at each entry. `Data` is opened only
briefly; a nested call finds it taken and falls through to the default, or for new results, asks to be called again.

The status bar is two standard text controls, so that screen readers can read it.

## Hidden folders

Their files stay in the index. Each volume has one bit a row for what is in a hidden folder, and a search takes those away from its matches. A change updates the bits of the rows it touched;
only a folder that was renamed or moved has them worked out again.

## Choices

- **No elevated helper.** Reading the MFT needs administrator rights, a UAC prompt and secured IPC. The normal scan takes 2 to 5 seconds per million files, inside the 10 second goal.
- **A mutex, not copies.** Changes hold it for a few milliseconds. Lookups, file writes and sorting happen outside it; a search itself holds it.
- **Refreshes rest** for thirty times as long as they take, so a busy disk with a large result on screen stays cheap. Typing never waits.

## Terms that only the disk can answer

`content:`, `dc:` and `da:` are no part of the index. Two more dates would cost 8 bytes per file for everybody, for something few searches need.
The parser puts such terms off (`Query.late`), and leaves something in their place that lets every row of the right kind through. After the ordinary search the search thread
takes the results 2,048 at a time: paths under the lock, disk without it. Every file and every megabyte checks whether a newer search has started. Because the terms are applied last, they must
all hold, which is why `|` and a negated group are refused with them and not answered wrongly.

Documents that are ZIP archives of XML are read part by part: the end of the file, the list of parts, then one part with text at a time. So pictures and videos in a presentation are never read,
and memory is bounded by the largest part allowed. Windows has filters for this (`IFilter`), but they would run the code of other programs on untrusted files inside this one.

Such results are not refreshed when files change: a search that reads thousands of files would run over and over while anything at all happens on the drive.

How often files were opened is no part of an index. `runs.txt` has at most 2,000 paths; a search that needs the counts first looks up the rows of those paths, by their names in the name order and then up their folders.
The order by count takes the few counted rows out of the name order and puts them first or last. The thread that asks for dates writes the file.

Duplicates are found by a 64-bit hash of the folded name, the size, or both. With terms that ask the disk they are looked for twice: before, so that
fewer files are asked, and after, because a file whose twin was ruled out is no duplicate any more.

## Network drives

`volumes` never asks a server anything, since one that is away can take a minute to answer and the thread that asks also keeps other drives current. A network drive is told
from another under the same letter by a hash of its server and share, which Windows knows locally. It counts as experimental: off until switched on, scanned only after a yes. After a scan the
top folder is opened once more; if that fails, half an index is thrown away and the old one stays.
It is watched like other drives, with a buffer of 64 KB because servers refuse larger ones. When the watch ends because the server went away, the program tries
to open the folder after 30 seconds, then after ever longer pauses up to 32 minutes, and scans it once when that works. The pauses start anew only after a watch that lasted an hour, so a
connection that comes and goes can't keep it scanning. The same goes for single folders.

## Folders and file lists

A folder in the settings gets an index of its own, just as a drive does, unless it is on an indexed drive or in another such folder. Its index file is named after a hash of the path,
and is deleted when the folder is taken out of the settings. A folder that can't be reached keeps the index it had.

A list is read again when its size or date changed, which is looked at every few seconds at most. It gives one index for each root in it. Those are labelled with the
list and the root, because a list may hold paths of a `C:` that has nothing to do with the one in this computer. They are never saved.

## Linux

`seekling-linux` is behind `sf` for Linux: `index`, `search`, `volumes`, and `serve`, which the window in `src/qt` talks to over a pipe. The window is C++ with Qt Widgets,
because that gives it the look, the dialogs and the accessibility of the desktop, and a crash in one of the two can't take the other along. It uses the engine unchanged and nothing from
`seekling-native`. On Windows it is empty, so its tests run only on Linux.

- The root of an index is `\`, and the engine joins names with `\` as always, so `path:` and `infolder:` need no second version.
  Only `path_of` writes `/`. A name that holds a `\` itself is printed right, but `path:` can't tell it from a folder; `exact:` finds it.
- Rows are numbered as they come, because inode numbers have 64 bits. The folders above the one that was indexed get rows as well.
- A scan enters file systems on local disks and leaves out `/proc`, `/sys`, `tmpfs`, overlays and servers, unless it starts inside one.
  It never follows links, and it enters no folder twice, going by device and inode.
- `sf serve` keeps its index current with `inotify`, because Btrfs and ext4 have no journal that a user may read. A report only marks the folder
  it came from; that folder is listed again and compared with the index, so lost or reordered reports about one name do no harm.
  If the kernel's queue overflows, everything is scanned again. A saved index does not follow anything.
- The folders above an indexed one are watched for its name, so that one that is deleted, renamed or made again is noticed. That, and a queue of reports
  that overflowed, causes a new scan, with a rest of ten times its length (0.5 to 60 seconds) before the next. F5 never waits. Once a quarter of the rows are dead, the index is made anew.
- Every folder needs a watch of its own. At most half of what the user may have are used (`max_user_watches`), and the rest of the folders are
  counted in the `state` line, so that the window can say that changes there are not seen.
- The disk is read without the lock on the index, so a slow disk doesn't hold up a search. `serve.rs` describes the lines on the pipe.
- A search that asks the disk keeps the records of its results and not their rows, because files go on changing meanwhile. Only a new scan gives records other numbers, and then the search is made again.
  Documents share 1 GiB for unpacking, counted by the most that each could need, so a few made for it can't take all the memory on a computer with many cores.
- The window asks for the rows on screen only, 256 at a time. After a change of the index row numbers mean nothing any more, so it searches again and selects the same paths.
  Before anything is done with files, every selected row has to be there; otherwise nothing is done at all.
- Names are bytes. One that isn't UTF-8 is found and shown, but not opened, moved or renamed, because Qt would turn it into another name.
- `alike.rs` in the engine lists files and what searches find among them. The tests make those files on Windows and on Linux, and both have to find just that.
- `sf serve` keeps the counts of opened files in `runs.txt` beside the index; the window says what was opened or renamed. Capitals matter there, and a
  path that isn't UTF-8 or has a line break or a backslash in it is not counted. Saved searches and own filters are in the window's `settings.ini`, and it tells `sf serve` the filters.

## PDF

`pdf.rs` in the engine doesn't use the table of objects at the end of a file, which is often damaged, but looks for the objects themselves. From the pages it follows only what text needs: the
content, fonts with their `ToUnicode` maps, and drawings used on the page. The result says whether it is whole. If not, only a hit counts, since "not in there" can't be known.

## Dates on the screen

The Created and Accessed columns are not in the index. The window asks for them row by row as they are drawn, a thread of their own fetches them, and the cells are drawn again. So a slow
disk never holds up the window. Sorting by them asks for all results, at most 100,000, on the search thread, and is not repeated when files change. Bold parts of a name are drawn by the program itself; a name that is selected, under the mouse or too long for its column is left to Windows.
