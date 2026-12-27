# Architecture

```
SwiftFind.exe (src/app)                  sf.exe (src/cli)
  window thread   search thread   index threads (journal drives, other drives)
        \              |              /
          Db: one index per drive, behind a mutex
                       |
     src/native: volumes, folder scan, change journal     src/engine: index, query, search, file
```

`engine` has no host access at all; its package declares no capabilities. `native` and `app` hold the Win32 calls.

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
  The driver behind it is probably `wcifs`, going by the pool tags; that is not proven. So the scan lists that folder but does not enter it.

The journal position is taken before the scan, so changes during it are replayed. The unprivileged journal call returns records with file and parent numbers but
**no names**. So records are reduced to a list of touched files, and each is opened by number to get its current names, size and date. Only the final state
counts, which makes replay safe to repeat.

An index is rebuilt when the journal's id changed, when it no longer reaches back to the saved position, or when the file is damaged. Meanwhile the old one stays searchable.

Drives without a journal have their own thread, so that a long scan never holds up journal updates. A drive that loses its journal is handed over to it.

### Drives without a journal

Those that Windows can read by itself (ReFS, FAT, FAT32, exFAT) are scanned when there is no usable saved index (none, a damaged one, or one of another
drive), when the user presses F5, and when the user rebuilds the index. Nothing else scans them: a saved index is loaded whatever its age, and there is no timer. A drive that loses its journal is scanned
once more, because its index has a place in a journal that is gone, and then follows the same rule.

Up to 0.1.1 they were scanned every 30 minutes. That turned out to be expensive with WinBtrfs (btrfs.sys 1.9.0, Windows 11 build 26300): each full pass over a
drive with 2.3 million files leaves about 220,000 more file system filter contexts in the kernel (pool tags `FMsl` and `FIcs`, with `FMfn`), about 250 MB. They
stay after the program ends, until Windows restarts. A pass seconds after another adds nothing. It looks as if the driver doesn't free
the contexts when it drops its cache, but that has not been proven with a debugger. The scan closes every folder it opens, so scanning less often is the only remedy here.
Plain listings by other programs cost the same, about one context and 1 KB a folder. So drives with any other file system are experimental: they
are off until ticked under "Indexed drives", and are never scanned without a yes to a question. Ticking one asks, and scans it once if it has no saved index; F5 and
a rebuild ask each time, and "No" goes on with the other drives. The index file of a drive that is switched off stays, so ticking it again needs no scan.

## Window

Plain Win32 written in Blood: a native title bar, edit box, owner-drawn buttons and a virtual list view that asks for each visible cell. There is no C shim.

Blood's own UI package was tried first. A trivial window with it used 122 MB of memory and took 675 ms to appear, against goals of 75 MB per million files and 500 ms. It
also delivered no right-clicks. The Win32 window appears in about 50 ms.

Mica is used for the title bar only. GDI text over Mica loses its opacity, so the rest is drawn in matching solid colours.

There is one instance per data folder, held by a named mutex until everything is saved. At log-off Windows may end the process as soon as
`WM_ENDSESSION` is answered, so a window subclass saves the settings and waits up to four seconds for the indexes before it answers.

Windows can call the window procedure again while it is running. `Look`, a plain copyable struct with handles and colours, is copied out at each entry. `Data` is opened only
briefly; a nested call finds it taken and falls through to the default, or for new results, asks to be called again.

The status bar is two standard text controls, so that screen readers can read it.

## Choices

- **No elevated helper.** Reading the MFT needs administrator rights, a UAC prompt and secured IPC. The normal scan takes 2 to 5 seconds per million files, inside the 10 second goal.
- **A mutex, not copies.** Changes hold it for a few milliseconds. Lookups, file writes and sorting happen outside it; a search itself holds it.
- **Refreshes rest** for thirty times as long as they take, so a busy disk with a large result on screen stays cheap. Typing never waits.
