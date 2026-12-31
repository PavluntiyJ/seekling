# Security

Found a hole? Report it privately through GitHub's **Security -> Report a vulnerability** (Private Vulnerability Reporting on this repository), and not in a public issue. Please leave out real file names and index files.

## What it can reach

Seekling runs with your rights and nothing more. There is no service, no elevated helper and no IPC, so
there is no path from another account into it. A planned elevated MFT helper was dropped once the normal scan was fast enough.

It opens drives only to list folders, read names, sizes and dates, and read the change journal through
`FSCTL_READ_UNPRIVILEGED_USN_JOURNAL`. That journal call gives record numbers without names. Each one is
then opened with your own rights, so files you may not see are never added. File contents are read only for a search
with `content:`, only of the files the rest of the search finds, and nothing of them is kept. Documents are unpacked by the program itself, with limits on every size and a check of every
offset; no filter or other code of another program is loaded for it, for PDFs neither. Files that are only in a cloud are not read, and neither are links: one could lead to any server, and Windows would sign in there as you.

It makes one kind of network connection of its own, and only after you said yes: at most once a day, whatever comes back, it asks `api.github.com` over HTTPS for the newest release. Only if the address of that server can't be found, as without a network, it tries again an hour later. It follows a redirect only on the same server. The request has the
name of the program and nothing about you or your files; GitHub sees your address, as with any web page. Three numbers are taken from the answer, the download page is fixed in the program, and
nothing is downloaded or run. The gear menu switches it off. A network drive that you switched on is read through Windows, as Explorer does; until then nothing on it is touched. The same goes for
folders and file lists on a server that you added: they are opened when the program starts, and Windows then signs in to that server as you.

On Linux the same rules hold. The index is kept in `~/.local/share/seekling`, which only you can read. Links are never followed, pipes and devices never opened, and file systems on servers are left out unless
you choose a folder on one. The window and `sf serve` talk through a private pipe. On the session bus the window offers one call, which brings it to the front.
`settings.ini` and `runs.txt` are in the same folder as the index and, like it, only you can read them, also in a folder given with `--data`. The window's menu switches the counting off and forgets the counts. `uninstall.sh` leaves all three, and `uninstall.sh --data` removes them.

## What it changes

Files change only when you ask for it. Renaming never replaces a file, and refuses names that Windows would read as something else. Deleting goes through
Explorer's own code, with its questions, and uses only what is selected: never the first result by default, and never a drive. Paths that
fail the check described under "Untrusted input" are left alone. If "Start with Windows" is ticked, it writes one value under your own `Run` key and removes it when unticked. The uninstaller removes it too. The installer writes only for your account: the program folder, the Start menu entry, a desktop shortcut if you tick it, and the entry in the list of installed apps. It downloads nothing.

## Your index is private data

An index lists every file name you can see. It is stored in `%LOCALAPPDATA%\Seekling`, which Windows
keeps private to your account and administrators. It is not encrypted. `settings.ini` beside it has the searches you saved; recent searches are never written. Since 0.3.0, `runs.txt` has the paths of up to 2,000 files opened from the list and how often, without times; the gear menu, under View, switches that off and forgets them. A portable copy keeps it beside the program, so
anyone who can read that folder can read your file names.

## Untrusted input

- Index files: magic, exact length and a checksum, then every offset, name, flag and record number, the name order, and that every
  file hangs from the root through folders only. Anything wrong means a rebuild. The checksum finds damage; it does not prove who
  wrote the file, so a program running as you can still plant a well-formed index with false names.
- Opening a result, showing it in its folder and "More options" hand Windows a full path on a drive letter, or in a folder on a server that you added, and nothing else, whatever
  the index says: no empty part, none that ends in a dot or a space, no `/`, second colon, wildcard or control character. Windows drops dots and spaces at the end of a name,
  so `x.exe.` would open `x.exe`; the program says that it left such a file out. Characters that turn the order of the letters around, which can make `x.exe` look like a document, show as a box in the list.
- Journal and MFT records: every length and offset is checked, and bad ones are skipped. Random bytes are part of the tests.
- Reports of changes on a watched drive: every length and step is checked, the paths are looked up on the disk before anything is believed, and
  random bytes are part of the tests.
- PDF files: one budget of 256 MB of work covers everything a file asks for, whatever it nests or repeats, and there are limits on objects, text, tables of letters, and drawings within
  drawings. What was cut short is never taken for a file without the text.
- Documents: at most 512 MB of text in one, and parts that claim the same bytes of the file twice make it damaged. Documents and PDF files that are read at the same time share 1 GiB of memory; the next one waits for room.
- `.efu` lists: at most 512 MB, 16 million lines, 64 columns and 256 roots; sizes, dates and attributes that are no numbers count as unknown. A damaged list leaves the old one in place. The paths in it
  are only names until you open one, and then the same check as for an index applies. A list can name files on any server, and Windows would sign in there as you. So the program never opens,
  reads or asks for the dates of a file on a server unless it is in a folder that you added, or in the one the list itself is in. The same goes for a drive letter that stands for a server, unless the list is on that drive.
- Parent chains stop after 512 steps, so a cycle can't hang it. Folders nested deeper than that are not indexed. The folder scan
  stops at the same depth, does not enter junctions or links, and on drives without NTFS lists a folder once if the driver gives it an id.
- Queries: limits on length and nesting, and a regular expression engine with a run-time budget.
- Files are written to a temporary name and then renamed, so an interrupted write leaves the old index.

## DLLs beside the program

Every DLL is loaded from System32 only, so one placed beside `Seekling.exe`, say in Downloads, is not picked up. The build sets this
in the program's header for the DLLs Windows loads at the start, and the program asks for the same rule for later ones. `scripts\ui.ps1` checks
it with planted copies. Version 0.1.0 lacked this. It does not help against someone who can replace `Seekling.exe` itself.

## Residual risks

- Any program running as you can read the index or send messages to the window. It could do the same with Explorer.
- "More options" loads other programs' Explorer extensions into Seekling. The normal menu does not.
- Programs are not signed, so SmartScreen may warn about them. Check `SHA256SUMS.txt`, or the build provenance of a file with `gh attestation verify`; the [README](README.md#get-started) shows how.
- Both programs are written in Rust, with its bounds checks, and with checks for numbers that overflow in release builds too. The few modules that call the system may use `unsafe`, where the compiler can't rule out memory errors; [AGENTS.md](AGENTS.md) names them. The window for Linux is C++.
- They contain a few libraries of others, which `THIRD-PARTY-NOTICES.md` names. `Cargo.lock` pins them by hash.
