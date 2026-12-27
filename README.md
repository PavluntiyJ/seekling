# SwiftFind

Finds files and folders by name on Windows 11, as fast as you can type. It is native, works entirely
offline, and is written in [Blood](https://github.com/anomalyco/blood). "SwiftFind" is a working name.

- Indexes every local drive that Windows can read by itself (NTFS, ReFS, FAT, FAT32, exFAT). On the development machine a drive with 1.7 million files takes 4 to 8 seconds the first time.
- Opens with results in about a sixth of a second after that.
- NTFS drives stay current through their change journal, usually within half a second. Other drives
  are scanned once, and again only when you press F5.
- Drives that need another driver, such as Btrfs, are experimental and off. The gear menu switches them on.
- Needs no administrator rights, installs no service, and sends nothing anywhere.

Measured numbers and how to repeat them are in [PERFORMANCE.md](PERFORMANCE.md). The search syntax is in
[docs/QUERY.md](docs/QUERY.md).

## Run it

Unpack the release and start `SwiftFind.exe`. For a portable copy that keeps its data beside it, put an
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
| Ctrl+C, Ctrl+Shift+C | copy paths, copy names |
| Alt+Enter | properties |
| Ctrl+1 to Ctrl+8 | filter buttons |
| Down, Up | move between the search box and the results |
| Escape | back to the search box, then clear it |
| F5, F1 | check drives for changes, search help |

The gear menu has the theme, a global shortcut, the indexed drives, and running in the notification area.
`settings.ini` in the data folder holds the same settings; `hotkey=` there takes any combination, `skip=` lists the
drives switched off, and `include=` the experimental ones switched on.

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
| `install-test.ps1` | checks `install.ps1` and `uninstall.ps1` with stand-in files, under the PowerShell that runs it |
| `mutants.ps1` | puts 85 bugs into copies of the source, one at a time, and checks that the tests notice (3 minutes) |
| `release.ps1` | all checks, then a zip and checksums in `dist` |
| `clean.ps1` | deletes build output |

Nothing here uses the network except `bootstrap.ps1`. There is no remote, and the checks fail if one is added.

## Known limits

- Folders your account may not read are not indexed. Neither is what is in `C:\ProgramData\Microsoft\Windows\Containers\Layers`, copies of Windows' own files
  that Windows Sandbox and the like use: opening them costs memory until Windows restarts.
- Changes made while the app is closed are found from the journal of the drive. If the journal has been overwritten since,
  the drive is indexed again while the old index stays searchable.
- Drives without a change journal show what was there at the last scan until you press F5, even after a restart.
- With the WinBtrfs driver every full scan of a Btrfs drive takes kernel memory that Windows gives back only when it restarts:
  about 250 MB for 2.3 million files. That is why such drives are off. Switching one on, F5 and a rebuild
  ask first, and nothing else scans it.
- Menus are light even in the dark theme, because Windows has no documented way to change that.
- "More options" shows Explorer's own menu for the first selected file; submenus such as Send to can be empty.
- The rest is in [ROADMAP.md](ROADMAP.md).
