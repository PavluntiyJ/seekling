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

- Index files: magic, exact length, a checksum, then every offset, parent, order entry and flag is checked. Anything
  wrong means a rebuild. The checksum finds damage; it does not prove who wrote the file.
- Journal and MFT records: every length and offset is checked, and bad ones are skipped. Random bytes are part of the tests.
- Parent chains stop after 512 steps, so a cycle can't hang it.
- Queries: limits on length and nesting, and a regular expression engine with a run-time budget.
- Files are written to a temporary name and then renamed, so an interrupted write leaves the old index.

## Residual risks

- Any program running as you can read the index or send messages to the window. It could do the same with Explorer.
- "More options" loads other programs' Explorer extensions into SwiftFind. The normal menu does not.
- Programs are not signed. Check `SHA256SUMS.txt`.
- Blood 0.0.23 is a young compiler. Its bounds checks are on in release builds, and all pointer use is confined to `src/native` and `src/app`.
