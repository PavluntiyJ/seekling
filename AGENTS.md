# Working on Seekling

Rules that must hold:

- The app has zero telemetry and crash reporting. It connects to nothing on its own, except to network drives, folders and file lists that the user explicitly added, and, only after the user said yes, once a day to GitHub to read the number of the newest release (`src/app/news.blood`). That request says nothing about the user, and nothing is downloaded or installed.
- Git remotes and GitHub Actions CI are permitted for development and releases, but never commit an index (`*.sfidx`), `settings.ini`, a real file name, personal paths/emails, or anything under `build`, `dist`, `reports` or `.toolchain`.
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
- Keep `is_layers` in `src/native/volume.blood` and in `scan.rs` of `crates/seekling-native` and `crates/seekling-linux`, and their tests. A new way to walk folders needs the same check.
- Full scans of a Btrfs drive through WinBtrfs also cost kernel memory until a restart, about 250 MB each. Don't run one unless the user asked for it.

Layout: `src/engine` (pure: index, query, search, file format, NTFS records), `src/native` (volumes, scan,
journal), `src/app` (window), `src/cli` (`sf` and the benchmarks), `src/qt` (the window for Linux, C++ and Qt), `src/linux` (`sf` for Linux; `scripts/linux.sh` builds and tests it). [ARCHITECTURE.md](ARCHITECTURE.md) explains why.

`crates/seekling-engine`, `seekling-native`, `seekling-app`, `seekling-cli` and `seekling-linux` are `src/engine`, `src/native`, `src/app`, `src/cli` and `src/linux` in Rust. `unsafe` is allowed only in `simd.rs` of the first, `win32.rs` and `watch.rs` of the second, `win/` of the third and `kernel.rs` of the last. Seekling moves to Rust part by part, and until the Blood code is removed
it is what is released. Check it with `cargo test` and `cargo clippy --all-targets -- -D warnings`, and with `experiments\parity\run.ps1`, which compares its
answers with those of the Blood engine. To check the window, copy `scripts`, `VERSION` and the two programs from `target\release` (into `build\bin`) to a folder of their own and run
`scripts\headless.ps1` with `ui.ps1`, `actions.ps1` or `smoke.ps1` there, one at a time: each makes a drive that the others would index. [fuzz/README.md](fuzz/README.md) says how to fuzz it.

After changing tests or the code they cover, run `scripts\mutants.ps1`. Before a commit run `scripts\ci.ps1 -Quick`; before a release `scripts\release.ps1`, which runs everything.
`scripts\bootstrap.ps1 -Hooks` makes Git run the quick checks for you.

Blood 0.0.28 things worth knowing:

- What is saved must not depend on `std.hash`, whose numbers change between versions. Use `engine.digest`.
- `blood guide list` and `blood show --sig NAME` are the reference. Don't guess an API.
- `blood check` misses errors that only show once code is reachable from a `main` or a test. Build too.
- There is no formatter yet; `format.ps1` checks whitespace. `windows:` in `package.blood` embeds the icon, version info and a default manifest; `resources.ps1` swaps in the app's manifest (Common-Controls 6 for themed controls) and sets DependentLoadFlags.
- `std.text.into_bytes`, `std.bytes.Bytes.from_vec`, `Bytes.into_str_lossy` and `Vec.into_str` move a buffer instead of copying it; reach for them when the input is already owned.
- A Win32 `BOOL*` or `DWORD*` parameter is `mut x: u32`. Passing `x: u32` compiles and fails at run time.
- A window procedure can be entered again while it is running. Never call Windows with the `Data` box open
  unless the call can't send messages.
- `Vec` doubles when it grows. Index columns are loaded with a little room so that one new file doesn't double them.
- Data drops after its last use, not at the end of the block. Measure memory while the data is still needed.
