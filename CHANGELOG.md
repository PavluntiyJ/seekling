# Changelog

## Unreleased

- The program counts how often each file is opened from its list. The gear menu, under View, has a column for it; a click on its heading puts the most opened first. `runcount:` finds what was opened before, `runcount:>5` what was opened more than five times.
- The counts are in `runs.txt` in the data folder: up to 2,000 paths, without times. The same menu switches counting off and forgets them.
- Switching a column on narrows the paths if there is no room for it.

## 0.2.1

- The program is now called Seekling; it was SwiftFind up to 0.2.0. It keeps its data in `%LOCALAPPDATA%\Seekling` and does not take over the old folder or the entry for starting with Windows.
- `content:` no longer follows symbolic links. One that leads to a foreign server made Windows sign in there.
- A damaged PDF, or `ansicontent:` with a character that the encoding doesn't have, could end the program.
- A small document that claims to hold endless text no longer keeps a search busy: over 512 MB of text it is not read.
- Dates and contents of files on a network drive are no longer asked for because a file list from elsewhere names them.
- A file list in `settings.ini` has to be a full path in a real folder. Some others switched off the check of servers.
- After deleting files in a folder on a server the program asked a wrong server whether they are gone.
- A PDF could make a `content:` search do far more work than its limit allows, and a search inside a large page could not be cancelled at once.
- A PDF whose fonts or packing can't be read is no longer counted as not having the text.
- `infolder:` takes whole folder names: `infolder:C:\src` no longer finds what is in `C:\src_backup`, and a part of a name, such as `infolder:sr`, finds nothing.
- `sf search` with `content:`, `dc:` or `da:` leaves out files on network drives and servers unless `--network` is given, and reads at most 100,000 files.
- A saved `.csv` puts `'` before a path that a spreadsheet would take for a formula.
- A path that ends in the name of a device, such as `C:\nul`, is not opened.
- An index file can no longer make `sf sync` and `sf watch` reach a server by the name of its drive.
- Opening an `.efu` list with very deep folders takes much less memory.
- A drive that answers nothing is no longer asked several times a second.
- `case:README` no longer makes `readme` bold, and the F1 example for sizes by name now works.
- `uninstall.ps1 -KeepData` keeps the `portable.txt` of a portable copy.
- `bootstrap.ps1` also downloads the library in `package.lock`. Without it the first build on a new computer failed.
- `bootstrap.ps1` works in a folder with Cyrillic letters or square brackets in its name.

## 0.2.0

- F2 renames a file in the list and never replaces another. Delete moves the selected files to the recycle bin, Shift+Delete deletes them for good; Windows asks before anything is gone for good.
- **Ctrl+C now copies the files themselves**, for pasting in Explorer; pasted as text they still give their paths. Ctrl+X cuts them. Ctrl+Shift+C copies the paths. Copying only names is in the menu.
- Results can be dragged to other programs, and "More options" is for all selected files.
- Folders can be hidden from the results, one by one or every folder of a name, from the right-click menu. The gear menu shows them again.
- Single folders, also on a server, and Everything's `.efu` file lists can be indexed, from the gear menu.
- What was searched for is bold in the names. Columns for the dates files were created and last read can be switched on, and sorted by.
- New search words: `infolder:`, `parent:`, `parents:`, `root:`, `empty:`, `len:`, `attrib:`, `filelist:`, `filelistfilename:`, `count:`, `startwith:`, `endwith:`, `ww:`, `dmdupe:`, `namepartdupe:`, `attribdupe:`, sizes in words, and characters written out such as `&lt:`.
- Ctrl+S saves the results as a table, as an Everything file list or as plain paths.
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
