# Contributing

Thanks for looking. Seekling is a small project: a bug report with steps to repeat it is as welcome as code.

## Set up

Building and running tests requires 64-bit Windows 11 (x64 with AVX2), PowerShell 7, the MSVC 2022 build tools with a Windows SDK, and Node 22.15 or later (used only to unpack LLVM). Documentation-only changes (`README.md`, `docs/`, `CHANGELOG.md`, templates) can be edited and sent as a PR from any operating system.

The build scripts are for PowerShell 7 (`pwsh`), not Windows PowerShell 5.1. If the execution policy refuses to run them, for example in a copy downloaded as a zip,
start them like this, which changes no setting:

```powershell
pwsh -ExecutionPolicy Bypass -File scripts\bootstrap.ps1
```

If you keep the repository deep in your folders, let Git use long paths: `git config core.longpaths true` in the clone, or `git clone -c core.longpaths=true`.

```powershell
scripts\bootstrap.ps1 -Hooks
```

That downloads the pinned compiler into `.toolchain`, checks its SHA-256 hash against `scripts\toolchain.json`, and makes Git run the quick checks before each commit.

`scripts\dev.ps1` builds and starts the app.

## Before you send a pull request

1. `scripts\ci.ps1 -Quick` must pass: toolchain, format, lint, privacy, tests, install scripts.
2. If you changed tests or code they cover, run `scripts\mutants.ps1`. It puts one bug at a time into a copy of the source and fails if no test notices. Add a mutant or two for new code.
3. If you changed the window, run `scripts\headless.ps1 ui.ps1` and `scripts\headless.ps1 actions.ps1`. They drive the real window on a hidden desktop.
4. Note user-visible changes in `CHANGELOG.md`, and in `docs/QUERY.md` if the search syntax changed.

GitHub Actions runs `scripts\ci.ps1 -Quick` and a release build on the pull request.

[AGENTS.md](AGENTS.md) has the rules that hold for everybody, people and coding agents alike, and what is worth knowing about Blood.
[ARCHITECTURE.md](ARCHITECTURE.md) explains why things are the way they are.

## What will not be merged

- Network access in the app beyond the look for a new version that the user agreed to: telemetry, crash reports, downloads, installing updates.
- A Windows service, a scheduled task, a request for administrator rights, or anything that starts the program again on its own.
- Scans that nobody asked for on drives where a scan costs kernel memory.
- Test data with real file names, `settings.ini`, and index files.

## Reports

Say which version, which file systems the drives have (`sf volumes` lists them), and what you did. **Leave out real file names and never attach an `.sfidx` file**: it holds the name of every file you can see. For security problems see [SECURITY.md](SECURITY.md).

By contributing you agree that your work is under the [MIT license](LICENSE) of this project.
