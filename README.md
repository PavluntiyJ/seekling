# Seekling

Finds files and folders by name on Windows 11, as fast as you can type. It is native, works entirely
offline, and is written in [Blood](https://github.com/anomalyco/blood), a young systems language with ownership checks and no garbage collector.
The project is not connected with voidtools or Everything, which inspired it.

- Indexes every local drive that Windows can read by itself (NTFS, ReFS, FAT, FAT32, exFAT). On the development machine a drive with 1.7 million files takes 4 to 8 seconds the first time.
- Opens with results in about a sixth of a second after that.
- NTFS drives stay current through their change journal, usually within half a second. Other fixed drives are scanned once
  and then watched while the program runs, which needs no further scan. USB drives are not watched, so that you can eject them.
- Renames, deletes, copies and cuts files, and drags them to other programs, with Windows' own questions and recycle bin.
- Searches in file contents, also of Office documents and PDFs, for duplicates, and by the dates files were made or last read, only when you ask for it.
- Network drives, single folders (also on a server) and Everything's `.efu` file lists can be added in the gear menu. Drives and folders on a server are scanned when you
  add them or press F5, and followed while the program runs if the server reports changes.
- Drives that need another driver, such as Btrfs, are experimental and off. The gear menu switches them on.
- Needs no administrator rights, installs no service, and sends nothing anywhere.

Measured numbers and how to repeat them are in [PERFORMANCE.md](PERFORMANCE.md). The search syntax is in
[docs/QUERY.md](docs/QUERY.md).

## Run it

Unpack the release and start `Seekling.exe`. For a portable copy that keeps its data beside it, put an
empty file named `portable.txt` in the same folder. To install it for your user, run
`powershell -ExecutionPolicy Bypass -File install.ps1` in the unpacked folder; `uninstall.ps1`, run the same way,
removes it together with its indexes.

It needs 64-bit Windows 11 and a processor with AVX2. Everything else it needs is
part of Windows.

| Key | Does |
|---|---|
| Ctrl+F | go to the search box |
| Enter, double-click | open |
| Ctrl+Enter | open the containing folder |
| Ctrl+C, Ctrl+X | copy or cut the files, to paste them in Explorer; pasted as text they give their paths |
| Ctrl+Shift+C | copy the paths |
| Ctrl+S | save the whole list as a table (`.csv`), an Everything file list (`.efu`), or plain paths (`.txt`) |
| F2 | rename in the list; an existing file is never replaced |
| Delete, Shift+Delete | to the recycle bin, for good (Windows asks first) |
| Alt+Enter | properties |
| Ctrl+1 to Ctrl+8 | filter buttons |
| Down, Up | move between the search box and the results |
| Escape | back to the search box, then clear it |
| Ctrl+H | save this search or filter; saved and recent searches |
| F5, F1 | check drives for changes, search help |

Right-click a result for the rest, such as hiding its folder, or every folder of that name, from the results.

The gear menu has the theme, a global shortcut, bold matches, columns for more dates and for how often you opened a file, the indexed drives, folders and file lists, the hidden folders, running in the notification area, and
starting with Windows. That last one is off until you tick it. It is one value under `HKCU\...\CurrentVersion\Run`; nothing starts the program again once it
has ended, and a second start only shows the window there is.
`settings.ini` in the data folder holds the same settings; `hotkey=` there takes any combination, `skip=` lists the
drives switched off, `include=` the experimental ones switched on, and each
`hide=` line a folder to hide: a full path, or a bare name such as `node_modules`. `saved=` lines are saved searches, `filter=` lines your own filters,
`folder=` lines single folders and `filelist=` lines `.efu` files.

`sf.exe` does the same from a terminal. Run `sf help`.

## Build it

You need PowerShell 7, the MSVC 2022 build tools with a Windows SDK, and Node 22.15 or later (only to
unpack LLVM). Everything else is downloaded into this folder, pinned and checked by hash.

```powershell
scripts\bootstrap.ps1
```
```powershell
scripts\build.ps1
```
```powershell
scripts\ci.ps1
```

| Script | Does |
|---|---|
| `dev.ps1` | quick build, then starts the app |
| `test.ps1`, `lint.ps1`, `format.ps1` | one kind of check |
| `benchmark.ps1` | synthetic benchmarks up to 10 million files |
| `smoke.ps1` | drives the real window and times it; `-AllDrives` includes real drives without a journal |
| `ui.ps1` | checks names for screen readers, scaling, Enter, selection and DLL loading in the real window |
| `actions.ps1` | checks renaming, deleting, a watched drive, a folder and a file list, 15 starts at once, and that handles and memory do not grow |
| `headless.ps1` | runs one of these scripts on a hidden desktop at low priority, so that no window gets in your way |
| `install-test.ps1` | checks `install.ps1` and `uninstall.ps1` with stand-in files, under the PowerShell that runs it |
| `compare.ps1` | times the same searches here and in an installed Everything 1.4, which runs as a separate instance |
| `mutants.ps1` | puts 249 bugs into copies of the source, one at a time, and checks that the tests notice |
| `release.ps1` | all checks, then a zip and checksums in `dist` |
| `clean.ps1` | deletes build output |

Of all the scripts, only `bootstrap.ps1` and `update-toolchain.ps1` use the network, to download the compilers and a library. GitHub Actions runs
`ci.ps1 -Quick` and a release build on every pull request and every push to `main`; the checks that drive the real window run on your own machine.

`experiments/` is an archive of early prototypes; CI does not build or test it.

## Known limits

- Folders your account may not read are not indexed. Neither is what is in `C:\ProgramData\Microsoft\Windows\Containers\Layers`, copies of Windows' own files
  that Windows Sandbox and the like use: opening them costs memory until Windows restarts.
- Changes made while the app is closed are found from the journal of the drive. If the journal has been overwritten since,
  the drive is indexed again while the old index stays searchable.
- Drives without a change journal are current only while the program runs. What changed while it was closed shows up after F5.
  If more happens at once than fits in the buffer, a note asks for F5; nothing is scanned on its own. USB drives need F5 for every change.
- A folder or network drive that went away while it was followed is looked for again after 30 seconds, then ever more rarely, up to every 32 minutes, and scanned once it is back. Some servers report no changes at all; those need F5.
- The Created and Accessed columns are read from the disk, for the rows on screen and to sort by them. Sorting that way takes up to 100,000 results. Rows from a file list have none.
- Up to 1,000 files can be deleted or dragged at once.
- With the WinBtrfs driver every full scan of a Btrfs drive takes kernel memory that Windows gives back only when it restarts:
  about 250 MB for 2.3 million files. That is why such drives are off. Switching one on, F5 and a rebuild
  ask first, and nothing else scans it.
- Menus are light even in the dark theme, because Windows has no documented way to change that.
- "More options" shows Explorer's own menu for the selected files; for files of several folders it is shorter. Submenus such as Send to can be empty.
- The rest is in [ROADMAP.md](ROADMAP.md).

## Compared with Everything

[Everything](https://www.voidtools.com) is older, tested by far more people, and can do more. It also has many more columns and optional HTTP and FTP servers,
uses a little less memory for each file, lists the files that only administrators may see, and was faster at `ext:exe`.

The table compares with Everything 1.4 only, going by measurements in [PERFORMANCE.md](PERFORMANCE.md), its
[FAQ](https://www.voidtools.com/faq/) and [documentation](https://www.voidtools.com/support/everything/) in December 2026. The numbers are not an
equal match:

- The times were measured in different ways. Seekling's search time is the one it shows in its status bar; Everything's is timed from outside, from
  sending the search to getting the first 50 results back.
- The number of files differs: 1.71 million for Seekling, 1.93 million for Everything.
- Everything ran first, so some of the drive may have been cached for Seekling.

| | Seekling | Everything |
|---|---|---|
| NTFS without administrator rights or a service | yes, through the unprivileged journal call; the first scan lists folders, so it takes seconds | needs its service or administrator rights |
| Names, paths, sizes, dates, wildcards, regular expressions, groups | yes | yes |
| Rename, delete, copy, cut, drag, Explorer's menu | yes | yes |
| Hidden folders, saved and recent searches, type words such as `video:` | yes | yes |
| Search in file contents, duplicates, created and accessed dates, filters of your own | yes; created and accessed dates are read from the disk when asked for | yes |
| How often a file was opened, as a column, an order and a search word | yes | yes |
| Network drives | yes, when switched on; followed while the program runs, no timer | yes |
| One folder instead of a whole drive | yes, also on a server | yes |
| Text in Word, Excel, PowerPoint, OpenDocument and EPUB files | yes, built in | through filters that are installed in Windows |
| Text in `.pdf` | yes, built in; no scanned pages | through a filter that is installed in Windows |
| Saving the results as a list | `.csv`, `.efu` and `.txt` | yes |
| Lists of files as a source, such as for drives that are away | yes, `.efu` | yes |
| Columns | name, path, size, type, dates; all but type can be sorted by | many more |
| HTTP and FTP servers, update check | none, on purpose | optional |
| Private memory, drive C: of one computer | 158 MB for 1.71 million files | 171 MB for 1.93 million, which includes those only administrators may see |
| The same for each million files | about 92 MB | about 89 MB |
| First index of that drive | 3.0 and 4.4 s (5.9 s in another run) | 8.6 and 12.2 s, with more files |
| Nine searches there, median of 15 each (timed differently, see above) | 0.7 to 8.7 ms; faster in eight | 1.5 to 44 ms; faster in `ext:exe` |
| License | MIT, with the source | an MIT-style licence; its site and licence text do not mention the source |

## Memory

A program that sits in memory all day must not grow. Scripts drive the real window over and over and fail if handles, drawing objects or private memory
grow. What is read from disk, such as indexes and documents, is treated as untrusted. Some drivers for other file systems make Windows keep memory until
it restarts, which is why such drives are off by default. [ARCHITECTURE.md](ARCHITECTURE.md) has the details, and [PERFORMANCE.md](PERFORMANCE.md) the numbers.

## License

[MIT](LICENSE). Use it, change it, take parts of it; keep the copyright notice. The programs contain parts of Blood's library, whose notices are in the release
archive. [CONTRIBUTING.md](CONTRIBUTING.md) says how to help.
