# Changelog

## Unreleased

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
