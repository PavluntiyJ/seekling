# Working on Seekling

Rules that must hold:

- The app has zero telemetry and crash reporting. It connects to nothing on its own, except to network drives, folders and file lists that the user explicitly added, and, only after the user said yes, once a day to GitHub to read the number of the newest release (`crates/seekling-app/src/win/http.rs`). That request says nothing about the user, and nothing is downloaded or installed.
- Git remotes and GitHub Actions CI are permitted for development and releases, but never commit an index (`*.sfidx`), `settings.ini`, `runs.txt`, a real file name, personal paths/emails, or anything under `build`, `dist`, `reports` or `target`.
- Owner commits (`PavluntiyJ`) must use the GitHub noreply email (`PavluntiyJ@users.noreply.github.com`).
- Tests touch real files only inside temporary folders they made.
- Do not install services, ask for elevation or change system settings.
- Index files, journal records, MFT records, PDFs, Office/ZIP documents and `.efu` lists are untrusted input. Check every offset, length and count.
- Report benchmark numbers only from a run, with the machine they came from.

## Never walk the container layers

**Do not list, search or measure `C:\ProgramData\Microsoft\Windows\Containers` recursively, nor `C:\`, `C:\ProgramData` or anything else above it without
leaving it out.** This holds for the app, the tests, and every command you type yourself, such as `Get-ChildItem -Recurse`, `du`, `find` or `rg`.

- Why: on Windows 11 build 26300, opening folders below `Containers\Layers` left handles open in Windows itself, whatever program opened them. Closing the program
  does not give the memory back, only a restart does. A few minutes of adding up folder sizes cost about 2.5 GB. The measurements are in [ARCHITECTURE.md](ARCHITECTURE.md#container-layers).
- To add up a folder above it, leave it out: `robocopy C:\ProgramData NULL /L /S /XJ /BYTES /NFL /NDL /NJH /R:0 /XD C:\ProgramData\Microsoft\Windows\Containers`.
  With `/L` nothing is copied.
- To check, without administrator rights: `(Get-Process -Id 4).HandleCount`. It was about 6,000 on a healthy machine and 546,000 after the leak. If it jumps
  while you work, stop what you are running and tell the user. Do not try again to make sure: each try can cost more memory.
- To recover, choose Restart. Shut down is not enough while Fast Startup is on, because it keeps the kernel. Never delete the folder: Windows needs it.
- Keep `is_layers` in `scan.rs` of `crates/seekling-native` and `crates/seekling-linux`, and their tests. A new way to walk folders needs the same check.
- Full scans of a Btrfs drive through WinBtrfs also cost kernel memory until a restart, about 250 MB each. Don't run one unless the user asked for it.

Layout, all under `crates` but the last: `seekling-engine` (pure: index, query, search, file format, NTFS records), `seekling-native` (Windows: volumes, scan,
journal), `seekling-app` (the window for Windows), `seekling-linux` (Linux: scan, inotify, the server behind the window), `seekling-cli` (`sf` for both, and the benchmarks),
and `src/qt` (the window for Linux, C++ and Qt; `scripts/linux.sh` builds and tests it). [ARCHITECTURE.md](ARCHITECTURE.md) explains why.

`unsafe` is allowed only in `simd.rs` of the engine, `win32.rs` and `watch.rs` of `seekling-native`, `win/` of `seekling-app` and `kernel.rs` of `seekling-linux`. Each such block says why it is sound.

Before a commit run `scripts\ci.ps1 -Quick`; before a release `scripts\release.ps1`, which runs everything. `git config core.hooksPath scripts/hooks` makes Git run the quick checks for you.
After changing tests of the engine or the code they cover, run `scripts\mutants.ps1`. [fuzz/README.md](fuzz/README.md) says how to fuzz what reads files.
To check the window, run `scripts\build.ps1` and then `scripts\headless.ps1` with `ui.ps1`, `actions.ps1` or `smoke.ps1`, one at a time: each makes a drive that the others would index.

Things worth knowing:

- What is saved must not depend on `std::hash`, whose numbers change between versions. Use `digest.rs` of the engine.
- Keep `panic = "unwind"` and `overflow-checks`. What a damaged document makes panic is caught in `guard.rs`, and sums of numbers out of files must not wrap around.
- A window procedure can be entered again while it is running. Never call Windows while the window's `Data` is borrowed unless the call can't send messages.
- `Vec` doubles when it grows. Index columns are loaded with a little room so that one new file doesn't double them.
- The programs take their version from `VERSION`, and `res/resources.rs` puts it, the manifest and the icon into them. `build.ps1` checks that they need no DLL that Windows lacks and load all from System32.
- `packaging/windows/seekling.iss` is the installer. What Seekling writes, or leaves in its folder, has to be known to it and to `uninstall.ps1` alike.
- After adding or removing a library run `scripts\notices.ps1`. Add one only if there is no reasonable way without it.
