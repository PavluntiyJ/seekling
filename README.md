# ![Seekling — Offline file search for Windows 11 and Linux](docs/seekling.svg)

<p align="center">
  <strong><a href="https://github.com/PavluntiyJ/seekling/releases/latest">Download for Windows or Linux x64</a></strong>
  &nbsp; · &nbsp; <a href="docs/QUERY.md">Search syntax</a>
  &nbsp; · &nbsp; <a href="CHANGELOG.md">What's new</a>
  &nbsp; · &nbsp; <a href="PERFORMANCE.md">Benchmarks</a>
</p>

**Find files and folders as you type.** Seekling indexes names, sizes and modification dates on your PC.
Search inside a PDF, narrow the list to today's downloads, or drag a result straight into another app.

Seekling runs without administrator rights or a background service. It sends no telemetry or crash reports.
It uses the network for sources you add yourself and, if you say yes when it asks, to look on GitHub once a day for a new version.
It tells you about one and never installs it by itself.

## Get started

1. On **64-bit Windows 11**, [download the latest release](https://github.com/PavluntiyJ/seekling/releases/latest) and run `Seekling-<version>-x64-setup.exe`.
   It installs for your account without administrator rights. The processor needs AVX2, which nearly every Windows 11 PC has. ARM PCs are not supported.
2. Open **Seekling** from the Start menu. To use it without installing, extract the ZIP for x64 instead and open **`Seekling.exe`**.
   For a portable copy, create an empty `portable.txt` beside it **before the first launch**.
3. Start typing. Press **Enter** to open a result or **Ctrl+Enter** to see it in its folder.

> [!NOTE]
> **Windows may say that it protected your PC.** Seekling has no paid code-signing certificate, so SmartScreen does not
> recognize it. If you downloaded it from the releases page above, choose **More info**, then **Run anyway**.
> You can check the download first, as shown below.

<details>
<summary><strong>Check that the download is genuine</strong></summary>

In PowerShell, compare the hash of the file with its line in `SHA256SUMS.txt` on the release page.

```powershell
Get-FileHash .\Seekling-*-x64* -Algorithm SHA256
```

GitHub also signs a record that each file was built from this repository by its release workflow.
With the [GitHub CLI](https://cli.github.com) installed and signed in, verify it by giving the name of your file:

```powershell
gh attestation verify .\Seekling-<version>-x64-setup.exe --repo PavluntiyJ/seekling
```

</details>

<details>
<summary><strong>Update, use the terminal or uninstall</strong></summary>

To update, run the installer of the newer version. It asks a running Seekling to quit and keeps your settings and indexes.
To uninstall, quit Seekling and remove it under **Settings → Apps → Installed apps**. You are asked whether settings and indexes go too.

The app is in `%LOCALAPPDATA%\Programs\Seekling` unless you chose another folder. For command-line searches,
run `.\sf.exe help` from there. For an installation without questions, start the installer with `/VERYSILENT`.

The ZIP has a script that installs the app too, for those who prefer to read what they run.
Open the extracted folder, right-click an empty area, choose **Open in Terminal** and run:

```powershell
powershell -ExecutionPolicy Bypass -File .\install.ps1
```

To remove a copy that this script made, quit Seekling and run the following command in its folder.
Omit `-KeepData` to remove its settings, indexes and counts of opened files as well.

```powershell
powershell -ExecutionPolicy Bypass -File .\uninstall.ps1 -KeepData
```

</details>

### On Linux

You need an x64 processor with AVX2, glibc 2.39 and Qt 6.4 or later. Extract `Seekling-<version>-linux-x64.tar.gz` and run
`./install.sh`: it installs for your account only, and Seekling appears in the application menu. Running the script of a newer version updates it, and
`~/.local/lib/seekling/uninstall.sh` removes it. On the first start you choose which folders are indexed. After that the list follows changes while Seekling runs.

The window uses Qt, so on KDE it looks like the other programs there. Searches are the same as on Windows, with `runcount:`,
filters of your own and saved searches; the menu for those is on Ctrl+D, since Ctrl+H shows hidden files on Linux. For a global shortcut, add Seekling under **Shortcuts** in the settings of your desktop.

## Try a search

| Type this | Find |
| --- | --- |
| `orbit ext:pdf` | PDFs with “orbit” anywhere in the name |
| `infolder:Downloads dm:today` | Items modified today under a folder named Downloads |
| `video: size:>1gb` | Videos larger than 1 GB |
| `dupe: ext:jpg` | JPG files with the same name, even in different folders |
| `ext:docx;pdf content:"launch window"` | Word documents and PDFs containing that phrase |

Seekling reads file contents only when you ask. Add a folder or extension to a `content:` search
to open fewer files. Scanned pages need a text layer.

**Save a shortcut for a frequent search.** Type `work:=path:projects !ext:tmp` and press **Ctrl+H**.
Now `work: report` looks for reports in project paths and skips temporary files.

[Explore all filters, wildcards and regular expressions](docs/QUERY.md) or press **F1** in Seekling.

## Work with results

| Keys | Action |
| --- | --- |
| **Ctrl+F** · **Esc** | Focus the search box. Press Esc again to clear it. |
| **↑** · **↓** | Move between the search box and the results. |
| **Ctrl+1** to **Ctrl+8** | Switch filters. |
| **Ctrl+H** | Save a search or revisit saved and recent searches. |
| **Ctrl+C** · **Ctrl+X** | Copy or cut files for Explorer. Pasting as text gives their paths. |
| **Ctrl+Shift+C** | Copy just the paths. |
| **Ctrl+S** | Export results as a table (`.csv`), file list (`.efu`) or paths (`.txt`). |
| **F2** · **Alt+Enter** | Rename without replacing an existing file, or open Properties. |
| **Delete** · **Shift+Delete** | Move to the Recycle Bin or delete permanently after confirmation. |
| **F5** | Check for changes. |

Right-click a result to hide its folder, hide all folders with the same name or open Explorer's
**More options** menu. Drag selected files to another app to use them there.

## Drives and privacy

Seekling automatically indexes local NTFS, ReFS, FAT, FAT32 and exFAT drives.
Use the **gear menu** to choose drives, add a single folder or network share, or load an `.efu`
file list to search a drive while it's disconnected.

| Source | When results change |
| --- | --- |
| NTFS with a change journal | Seekling follows changes and catches up after you reopen it. |
| Other fixed drives | Changes appear while the app runs. Press **F5** to catch up after a break. |
| USB drives | Press **F5** to refresh. Seekling leaves them free to eject. |
| Network drives and folders you add | Seekling scans on addition and follows changes if the server reports them. Otherwise use **F5**. |

<details>
<summary><strong>Settings and local data</strong></summary>

The gear menu controls the theme, global shortcut, bold matches, date columns, hidden folders and
notification icon. **Start with Windows** is off by default. It adds one per-user startup entry.
Launching Seekling again brings the existing window forward.

Settings and indexes live in `%LOCALAPPDATA%\Seekling` or in `data` beside a portable copy.
Indexes contain file names and paths. Keep them private. Recent searches stay in memory.

| In `settings.ini` | Controls |
| --- | --- |
| `hotkey=` | Global shortcut |
| `skip=` · `include=` | Disabled drives and experimental drives you enabled |
| `folder=` · `filelist=` | Added folders and `.efu` lists |
| `hide=` | A full folder path or a name such as `node_modules` |
| `saved=` · `filter=` | Saved searches and custom filters |

**Since 0.3.0** Seekling counts how often you open files from results by default.
Under **View**, enable **Times Opened column**, turn off **Count what I open** or choose
**Forget what I opened**. The local `runs.txt` stores up to 2,000 paths with counts and no timestamps.

</details>

<details>
<summary><strong>Indexing limits, experimental drives and file actions</strong></summary>

- Seekling skips folders your account cannot read and Windows container layers, where opening folders can consume kernel memory until a restart.
- If the NTFS journal has rolled over, Seekling rebuilds the index while the previous one stays searchable.
- If too many changes arrive at once on a watched drive, Seekling asks you to press **F5**.
  It retries disconnected folders and shares after 30 seconds, backing off to 32 minutes, and rescans when they return.
- Drives that require extra drivers, including WinBtrfs, are experimental and off by default.
  Each full WinBtrfs scan can consume kernel memory until a restart. Enabling a drive, refreshing it and rebuilding its index require confirmation.
- Seekling reads creation and access dates from disk for visible rows and when sorting up to 100,000 results.
  File lists lack these dates.
- You can delete or drag up to 1,000 files at once. Explorer may show fewer commands for selections across folders.
  Submenus such as **Send to** may be empty. Windows menus stay light in dark mode.

</details>

## Build from source

Seekling is written in [Rust](https://www.rust-lang.org), with a plain Win32 window on Windows and a Qt window on Linux.
On Windows, use **PowerShell 7**, **rustup** and **MSVC 2022 Build Tools** with a Windows SDK.
[Contributing](CONTRIBUTING.md#set-up) has the commands that install them.

```powershell
.\scripts\dev.ps1
.\scripts\ci.ps1 -Quick
```

`dev.ps1` builds and starts the app. The first build fetches the pinned compiler and libraries.
Without `-Quick`, `ci.ps1` also makes a release build, runs benchmarks and drives real windows on your desktop,
which take the focus while it runs. On Linux, `scripts/linux.sh package` builds the window and `sf`, tests the window and makes the archive.

<details>
<summary><strong>Development and verification scripts</strong></summary>

| Under `scripts\` | Purpose |
| --- | --- |
| `dev.ps1` | Build and launch the app. |
| `build.ps1` | Build the release programs. |
| `test.ps1` · `lint.ps1` · `format.ps1` | Run the tests, Clippy, or the format check (`-Fix` formats). |
| `benchmark.ps1` | Run synthetic benchmarks with up to 10 million files. |
| `smoke.ps1` | Time the real window. `-AllDrives` includes drives without a journal. |
| `ui.ps1` | Check accessibility, scaling, selection, opening files and DLL loading. |
| `actions.ps1` | Check file operations, watched sources, concurrent starts, memory and handle use. |
| `headless.ps1` | Run a window check on a hidden desktop at low priority. |
| `install-test.ps1` | Exercise installation and removal with temporary stand-ins. |
| `mutants.ps1` | Introduce one bug at a time to see whether the engine's tests catch it (needs cargo-mutants). |
| `release.ps1` | Run all checks and create the ZIP and checksums in `dist`. |
| `release-notes.ps1` | Preview the GitHub release notes for the version in `VERSION`. |
| `notices.ps1` | Write `THIRD-PARTY-NOTICES.md` after a library was added or removed. |
| `clean.ps1` | Remove build output. |

GitHub Actions runs quick checks and a release build on pushes to `main` and pull requests.
Run the window checks locally.

</details>

[Architecture](ARCHITECTURE.md) · [Roadmap](ROADMAP.md) · [Contributing](CONTRIBUTING.md) · [Security](SECURITY.md)

[MIT license](LICENSE) · [Notices](THIRD-PARTY-NOTICES.md) of the libraries in the programs
