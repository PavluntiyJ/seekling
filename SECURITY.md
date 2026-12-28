# Security

## What it can reach

SwiftFind runs with your rights and nothing more. There is no service, no elevated helper and no IPC, so
there is no path from another account into it. A planned elevated MFT helper was dropped once the normal scan was fast enough.

It opens drives only to list folders, read names, sizes and dates, and read the change journal through
`FSCTL_READ_UNPRIVILEGED_USN_JOURNAL`. That journal call gives record numbers without names. Each one is
then opened with your own rights, so files you may not see are never added. File contents are never read.

It makes no network connection. `WS2_32.dll` is in the import table because Blood's runtime links it.

## Your index is private data

An index lists every file name you can see. It is stored in `%LOCALAPPDATA%\SwiftFind`, which Windows
keeps private to your account and administrators. It is not encrypted. A portable copy keeps it beside the program, so
anyone who can read that folder can read your file names.

## Untrusted input

- Index files: magic, exact length and a checksum, then every offset, name, flag and record number, the name order, and that every
  file hangs from the root through folders only. Anything wrong means a rebuild. The checksum finds damage; it does not prove who
  wrote the file, so a program running as you can still plant a well-formed index with false names.
- Opening a result, showing it in its folder and "More options" hand Windows a full path on a drive letter and nothing else, whatever
  the index says: no empty part, none that ends in a dot or a space, no `/`, second colon or control character. Windows drops dots and spaces at the end of a name,
  so `x.exe.` would open `x.exe`; the program says that it did not open such a file.
- Journal and MFT records: every length and offset is checked, and bad ones are skipped. Random bytes are part of the tests.
- Parent chains stop after 512 steps, so a cycle can't hang it. Folders nested deeper than that are not indexed. The folder scan
  stops at the same depth, does not enter junctions or links, and on drives without NTFS lists a folder once if the driver gives it an id.
- Queries: limits on length and nesting, and a regular expression engine with a run-time budget.
- Files are written to a temporary name and then renamed, so an interrupted write leaves the old index.

## DLLs beside the program

Every DLL is loaded from System32 only, so one placed beside `SwiftFind.exe`, say in Downloads, is not picked up. The build sets this
in the program's header for the DLLs Windows loads at the start, and the program asks for the same rule for later ones. `scripts\ui.ps1` checks
it with planted copies. Version 0.1.0 lacked this. It does not help against someone who can replace `SwiftFind.exe` itself.

## Residual risks

- Any program running as you can read the index or send messages to the window. It could do the same with Explorer.
- "More options" loads other programs' Explorer extensions into SwiftFind. The normal menu does not.
- Programs are not signed. Check `SHA256SUMS.txt`.
- Blood 0.0.25 is a young compiler. Its bounds checks are on in release builds, and all pointer use is confined to `src/native` and `src/app`.
