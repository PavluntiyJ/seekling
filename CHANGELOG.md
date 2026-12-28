# Changelog

## Unreleased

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
