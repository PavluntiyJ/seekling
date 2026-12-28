# Working on SwiftFind

Rules that must hold:

- The app itself stays completely offline with zero telemetry, crash reporting or update checks: it connects to nothing on its own, except to network drives, folders and file lists that the user explicitly added.
- Git remotes and GitHub Actions CI are permitted for development and releases, but never commit an index (`*.sfidx`), `settings.ini`, a real file name, personal paths/emails, or anything under `build`, `dist`, `reports` or `.toolchain`.
- Owner commits (`PavluntiyJ`) must use the GitHub noreply email (`PavluntiyJ@users.noreply.github.com`).
- Tests touch real files only inside temporary folders they made.
- Do not install services, ask for elevation or change system settings.
- Index files, journal records, MFT records, PDFs, Office/ZIP documents and `.efu` lists are untrusted input. Check every offset, length and count.
- Report benchmark numbers only from a run, with the machine they came from.

Layout: `src/engine` (pure: index, query, search, file format, NTFS records), `src/native` (volumes, scan,
journal), `src/app` (window), `src/cli` (`sf` and the benchmarks). [ARCHITECTURE.md](ARCHITECTURE.md) explains why.

After changing tests or the code they cover, run `scripts\mutants.ps1`. Before a commit run `scripts\ci.ps1 -Quick`; before a release `scripts\release.ps1`, which runs everything.
`scripts\bootstrap.ps1 -Hooks` makes Git run the quick checks for you.

Blood 0.0.25 things worth knowing:

- `blood guide list` and `blood show --sig NAME` are the reference. Don't guess an API.
- `blood check` misses errors that only show once code is reachable from a `main` or a test. Build too.
- There is no formatter yet; `format.ps1` checks whitespace. `windows:` in `package.blood` embeds the icon, version info and a default manifest; `resources.ps1` swaps in the app's manifest (Common-Controls 6 for themed controls) and sets DependentLoadFlags.
- `std.text.into_bytes`, `std.bytes.Bytes.from_vec`, `Bytes.into_str_lossy` and `Vec.into_str` move a buffer instead of copying it; reach for them when the input is already owned.
- A Win32 `BOOL*` or `DWORD*` parameter is `mut x: u32`. Passing `x: u32` compiles and fails at run time.
- A window procedure can be entered again while it is running. Never call Windows with the `Data` box open
  unless the call can't send messages.
- `Vec` doubles when it grows. Index columns are loaded with a little room so that one new file doesn't double them.
- Data drops after its last use, not at the end of the block. Measure memory while the data is still needed.
