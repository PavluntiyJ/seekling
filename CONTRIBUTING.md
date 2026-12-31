# Contributing

Thanks for looking. Seekling is a small project: a bug report with steps to repeat it is as welcome as code.

## Set up

Building and running tests on Windows requires 64-bit Windows 11 (x64), PowerShell 7, [rustup](https://rustup.rs) and the MSVC 2022 build tools with a Windows SDK. Documentation-only changes (`README.md`, `docs/`, `CHANGELOG.md`, templates) can be edited and sent as a PR from any operating system.

If you don't have the tools yet, these commands install them. In the Visual Studio Installer, the C++ part is the workload
**Desktop development with C++** with its recommended components, which include a Windows SDK.

```powershell
winget install Microsoft.PowerShell
winget install Rustlang.Rustup
winget install Microsoft.VisualStudio.2022.BuildTools --override "--wait --passive --add Microsoft.VisualStudio.Workload.VCTools --includeRecommended"
```

The first `cargo` command in this repository makes rustup install the compiler that `rust-toolchain.toml` names, and fetches the libraries in `Cargo.lock`.

Only the installer needs [Inno Setup](https://jrsoftware.org/isinfo.php) 7.1, which `scripts\setup-test.ps1`, `scripts\release.ps1` and a full `scripts\ci.ps1` use:

```powershell
winget install --id JRSoftware.InnoSetup.7 --exact
```

The build scripts are for PowerShell 7 (`pwsh`), not Windows PowerShell 5.1. If the execution policy refuses to run them, for example in a copy downloaded as a zip,
start them like this, which changes no setting:

```powershell
pwsh -ExecutionPolicy Bypass -File scripts\dev.ps1
```

If you keep the repository deep in your folders, let Git use long paths: `git config core.longpaths true` in the clone, or `git clone -c core.longpaths=true`.

`scripts\dev.ps1` builds and starts the app, with its data in `build\data`. This makes Git run the quick checks before each commit:

```powershell
git config core.hooksPath scripts/hooks
```

On Linux, `scripts/linux.sh` checks, builds and packs; it says at its top what it needs. Clippy can look at the code for the other system too, after
`rustup target add x86_64-unknown-linux-musl` on Windows or `rustup target add x86_64-pc-windows-msvc` on Linux.

Documentation, the PowerShell scripts, and trying the app with Narrator or a contrast theme need no Rust at all. [ROADMAP.md](ROADMAP.md) lists what is worth doing next.

## Before you send a pull request

1. `scripts\ci.ps1 -Quick` must pass: format, lint, privacy, licenses, tests, install scripts.
2. If you changed tests of the engine or code they cover, run `scripts\mutants.ps1`. It needs [cargo-mutants](https://mutants.rs), puts one bug at a time into a copy of the engine's changed code and lists those that no test notices.
3. If you changed the window, run `scripts\build.ps1`, `scripts\headless.ps1 ui.ps1` and `scripts\headless.ps1 actions.ps1`. They drive the real window on a hidden desktop.
4. If you changed the installer in `packaging/windows`, run `scripts\build.ps1` and `scripts\setup-test.ps1`. It never touches a Seekling you have installed.
5. Note user-visible changes in `CHANGELOG.md`, and in `docs/QUERY.md` if the search syntax changed.

GitHub Actions runs `scripts\ci.ps1 -Quick` and a release build on the pull request, and `scripts/linux.sh` on Linux.

[AGENTS.md](AGENTS.md) has the rules that hold for everybody, people and coding agents alike.
[ARCHITECTURE.md](ARCHITECTURE.md) explains why things are the way they are.

## What will not be merged

- Network access in the app beyond the look for a new version that the user agreed to: telemetry, crash reports, downloads, installing updates.
- A Windows service, a scheduled task, a request for administrator rights, or anything that starts the program again on its own.
- Scans that nobody asked for on drives where a scan costs kernel memory.
- Test data with real file names, `settings.ini`, and index files.

## Reports

Say which version, which file systems the drives have (`sf volumes` lists them), and what you did. **Leave out real file names and never attach an `.sfidx` file**: it holds the name of every file you can see. For security problems see [SECURITY.md](SECURITY.md).

By contributing you agree that your work is under the [MIT license](LICENSE) of this project.
