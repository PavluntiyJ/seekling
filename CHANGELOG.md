# Changelog

## Unreleased

### Fixed

- With more than 10,000 results selected, pressing **Ctrl+A** again after new files had come in made the next refresh drop the whole selection.

## 0.3.1

### New

- **An installer for Windows**, in English and Russian. It installs for your account without administrator rights, adds Seekling to the Start menu and to the list of installed apps, and updates an earlier copy while keeping settings and indexes. The ZIP is still there.

## 0.3.0

**Seekling now runs on Linux.** The programs are written in Rust instead of Blood. Indexes, settings and saved searches from 0.2.1 still load.

### New

- **Linux:** a Qt window that fits into KDE, the same search language, and an index that follows changes while Seekling runs.
- **Times Opened** shows how often you opened files from results. Enable the **Times Opened column** under **View** (on Linux, right in the menu) and click its heading to put frequently opened files first. Search for `runcount:` or narrow it to `runcount:>5`.
- The counts are on by default and stay in `runs.txt` in the data folder, with up to 2,000 paths and no times. **Count what I open** switches them off, and **Forget what I opened** clears them.
- Seekling can look on GitHub for a new version, at most once a day. It asks you first, sends nothing about you, and never downloads or installs anything. **Look for new versions** in the gear menu switches it on or off.

### Search

- Building an index, `path:` and `ext:` searches, and looking for text in files and Office documents are faster. The numbers are in [PERFORMANCE.md](https://github.com/PavluntiyJ/seekling/blob/main/PERFORMANCE.md).
- `*` and `?` in quotes, or written out as `&#42:` and `&#63:`, mean themselves, also in `filelist:` and next to real wildcards.
- `name:` searches the name only. `!` finds the right files when the word is in the name of an indexed folder itself.
- Your own filters work after `!`, also with dates, and next to `regex:` and `filelist:`. `!count:` is refused, because it has no clear meaning.
- A PDF or Office document that could only be read in part no longer counts as one without the text. Damaged or malicious documents and file lists take less time and memory.
- Results of `attrib:` searches refresh when a file's attributes change.

### Working with results

- When results change, the rows you selected stay selected and new ones are not added, also after **Ctrl+A**. With more than 10,000 rows selected this holds only if you selected everything; otherwise the selection is cleared.
- Commands act only on what is selected. Only **Enter** in the search box opens the first result by itself. A command with a limit says so instead of taking only the first files.
- A name under the mouse is no longer drawn twice, one on top of the other.
- The window no longer stops responding for minutes when a program that reads the screen or operates it asks for all rows of a long list. It gets the first few thousand.
- Saving the list keeps an older file of that name until the new one is complete.
- Files that you move, rename or delete in added folders and on servers without a change report update in the results at once.
- On keyboards with AltGr, typing a character in the list no longer triggers a shortcut.
- Names with characters that reverse the order of letters show a box in their place.
- The path column shrinks to make room when you enable another column.

### Reliability and terminal

- An unusual path on a drive without a change journal can no longer make the saved index unreadable.
- On Windows, `sf` refuses arguments that it does not know instead of guessing.

## 0.2.1

**SwiftFind is now Seekling.** This release makes document searches more reliable and limits when a search can contact a server.

> [!IMPORTANT]
> **Upgrading from SwiftFind 0.2.0 or earlier?** Seekling starts with a new data folder at `%LOCALAPPDATA%\Seekling`.
> It leaves your old data and startup entry in place. If you enabled **Start with Windows** in SwiftFind,
> turn it off there before enabling it in Seekling.

### Search and documents

- **Folder names match exactly.** `infolder:C:\src` includes subfolders of `src` and excludes `src_backup`. Partial names such as `infolder:sr` no longer match `src`.
- **PDF searches stop sooner** when you change the query, even on large pages. Seekling limits processing work and skips documents that expand beyond 512 MB of text.
- A damaged PDF or a character that `ansicontent:` cannot encode no longer crashes the app. Unreadable PDF fonts or compressed data no longer count as proof that text is absent.
- `case:README` highlights only matches with the right capitalization. The named size example in **F1** now works.

### Files and network access

- `content:` skips symbolic links, which could trigger Windows authentication on a remote server.
- Imported file lists no longer trigger remote date or content lookups. File lists in `settings.ini` require a full path in a real folder. After a network deletion, Seekling checks the correct server.
- `sf search` reads up to 100,000 files for `content:`, `dc:` and `da:`. These searches skip network locations unless you pass `--network`. An index can no longer redirect `sf sync` or `sf watch` to a server.
- CSV exports prefix possible spreadsheet formulas with an apostrophe. Seekling refuses to open paths ending in reserved device names such as `C:\nul`.

### Performance and setup

- Deeply nested `.efu` lists use less memory. Seekling retries unresponsive drives less often.
- `uninstall.ps1 -KeepData` preserves `portable.txt` so portable copies can find their data again.
- `bootstrap.ps1` fetches the dependency in `package.lock` on a fresh setup and supports paths containing Cyrillic letters or square brackets.

## 0.2.0

- F2 renames a file in the list and never replaces another. Delete moves the selected files to the recycle bin, Shift+Delete deletes them for good; Windows asks before anything is gone for good.
- **Ctrl+C now copies the files themselves**, for pasting in Explorer; pasted as text they still give their paths. Ctrl+X cuts them. Ctrl+Shift+C copies the paths. Copying only names is in the menu.
- Results can be dragged to other programs, and "More options" is for all selected files.
- Folders can be hidden from the results, one by one or every folder of a name, from the right-click menu. The gear menu shows them again.
- Single folders, also on a server, and `.efu` file lists can be indexed, from the gear menu.
- What was searched for is bold in the names. Columns for the dates files were created and last read can be switched on, and sorted by.
- New search words: `infolder:`, `parent:`, `parents:`, `root:`, `empty:`, `len:`, `attrib:`, `filelist:`, `filelistfilename:`, `count:`, `startwith:`, `endwith:`, `ww:`, `dmdupe:`, `namepartdupe:`, `attribdupe:`, sizes in words, and characters written out such as `&lt:`.
- Ctrl+S saves the results as a table, as a `.efu` file list or as plain paths.
- `content:` searches in files, also in Word, Excel, PowerPoint, OpenDocument, EPUB and PDF documents and in older text files, `dupe:` and `sizedupe:` find duplicates, `dc:` and `da:` go by the dates files were created and last read. None of it makes the index larger.
- Filters of your own: type `work:=path:projects !tmp`, press Ctrl+H, and `work:` stands for that search.
- Network drives can be switched on under "Indexed drives", and are followed while the program runs. One that went away is found again by itself. If the server goes away during a scan, the old index stays.
- Ctrl+H saves searches and brings back saved and recent ones. Recent ones are never written to the disk.
- `case:` for searches where capitals matter, and `audio:`, `video:`, `pic:`, `doc:`, `zip:` and `exe:` for kinds of files.
- F5 also starts watching a drive again whose watch had ended.
- Released under the MIT license; the licence texts of the program, of Blood and of the Unicode data are in the archive.
- Drives without a change journal stay current while the program runs, without a scan. USB drives are left alone so that they can be ejected.
- "Start with Windows" in the gear menu. Off unless ticked. A second start by Windows ends silently.
- Sorting a million results by size or date takes about 15 ms instead of about 80.
- If the window was closed while Windows ran a message loop of its own, such as during a drag, the program can no longer go on without a window.
- A file or folder whose name ends in a dot or a space is no longer opened, because Windows would drop that and could open another file: `x.exe` instead of `x.exe.`. A message says so.

## 0.1.3

- Searches with `path:`, `exact:` and rare or non-ASCII text are faster, and a search that a newer one replaced stops sooner.
- Built with Blood 0.0.25. The icon and version info are embedded from `windows:` in `package.blood`; `resources.ps1` now only swaps in the app manifest and sets DependentLoadFlags.
- Query folding, path text and ASCII name decoding reuse their buffers instead of copying them, and a journal batch reuses one 64 KiB lookup buffer.
- Only drives that Windows can read by itself (NTFS, ReFS, FAT, FAT32, exFAT) are indexed on their own. Others, such as Btrfs, are experimental and off until ticked under "Indexed drives", with a warning. **A Btrfs drive indexed by 0.1.2 goes off with this version.** Its index is kept, so ticking the drive brings it back without a scan.
- The scan no longer enters `C:\ProgramData\Microsoft\Windows\Containers\Layers`, where Windows keeps copies of its own files for containers. A scan there cost up to about 290 MB of kernel memory until Windows restarts.
- Unticking a drive stops its scan at once.
- Indexes are tidied and saved while the program runs, not only at its end, and at log-off or shutdown too.
- A folder move read out of order can no longer make two folders contain each other and drop both.
- The scan of a drive without NTFS can no longer run in circles, and stops at the depth limit.
- Another stick under the same letter is noticed. A drive whose journal comes or goes no longer drops out of the results.
- One program per data folder, however the folder is written. Starting again right after quitting waits for the old one to finish.
- The settings menu and F5 no longer wait for slow drives.
- An index of 0.1.0 no longer replaces a newer one.
- Ctrl+Enter and "More options" check a path as opening does, and paths with `..`, streams or control characters are refused.
- A theme or scale change while the settings menu is open no longer leaves broken fonts and colours. Refreshing a large result with a selection is faster, and remembered file types are limited.
- `sf sync` and `sf watch` no longer crash on an empty index, nor `sf index` on a damaged first MFT record.
- The install and uninstall scripts work in Windows PowerShell 5.1 and install to the root of a drive. They take [ and ] in folder names literally; before, the uninstaller could delete the program's files in a neighbouring folder.

## 0.1.2

- Drives without a change journal (FAT, exFAT, Btrfs) are no longer scanned every 30 minutes, nor at a start because their index is old. They are scanned when they have no usable index, and on F5. With WinBtrfs every full scan costs about 250 MB of kernel memory until Windows restarts.
- F5 and "Rebuild the index" ask before they scan a Btrfs drive. "No" is the default and goes on with the other drives.
- A drive that loses its journal is scanned once more, then only on F5. If the journal was away only during a scan, live updates start again.
- `sf volumes` says which drives have no journal.
- `smoke.ps1` leaves out real drives without a journal unless it is given `-AllDrives`, and checks F5 on a small temporary drive instead.

## 0.1.1

Fixes from an independent audit. Indexes from 0.1.0 are taken over if they pass the stricter checks.

- Live updates: files are no longer shown in a wrong folder, or without one, when Windows reuses record numbers of deleted files. What was in a deleted folder goes with it. A deleted file goes even if its number now belongs to a file you may not open.
- `regex:` works inside `<...>` and together with the filter buttons.
- Names with a dotted capital I, a Kelvin sign or half a surrogate pair are found in large indexes too.
- `dm:` no longer finds files without a date and follows clock changes; `size:1.5mb` means up to just under 1.6 MB.
- Results refresh when a listed file changes so that it no longer fits `size:` or `dm:`.
- Enter waits for the results of what you typed, instead of opening one of the search before.
- DLLs are loaded from System32 only, and no `vcruntime140.dll` is shipped any more.
- Index files and MFT records are checked more strictly. Only full paths on a drive are opened.
- Copies of a drive with the same serial number no longer share an index. A drive that loses its journal is scanned regularly.
- Column widths follow the display scale, scale changes don't leak images, the focused row stays put over refreshes, and copying over 100,000 paths asks first.
- Names for screen readers, a readable status bar, and the colours of Windows' contrast themes.
- The uninstaller handles relative folders and portable copies.
- Tests for all of this, and `mutants.ps1`, which checks that the tests notice injected bugs.

## 0.1.0

First version.

- Indexes NTFS and other local drives without administrator rights, and keeps NTFS drives current from the change journal.
- Search by text, wildcards, regular expressions, extension, kind, path, size and date, with and, or, not and groups.
- Native window with light and dark themes, filters, sorting, multiple selection, a notification icon and a global shortcut.
- `sf` command line, local CI, benchmarks, portable zip, and per-user install and uninstall scripts.
