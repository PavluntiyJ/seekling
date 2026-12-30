# Performance

Unless a section says otherwise, measured on 2026-12-26 with version 0.1.1 (then called SwiftFind) on one machine: Ryzen 7 9700X (8 cores), 32 GB RAM, Windows 11 Pro
build 26300. Other machines will differ. Repeat with `scripts\benchmark.ps1` and `scripts\smoke.ps1`.

## In Rust, on Windows

Measured on 2026-12-30 on the same machine: the last build in Blood (commit cb3009f) and the same program in Rust. `sf bench 1000000`, medians of three runs each, taken in turns, in ms, with other
programs open.

| Made-up index, 1M files | Blood | Rust |
|---|---|---|
| Build | 161 | 138 |
| Load | 27 | 20 |
| Search median | 1.3 | 1.0 |
| Search p95 | 4.3 | 2.4 |
| `path:shader` | 4.5 | 2.6 |
| Sort by size | 14 | 14 |
| Sort by path | 17 | 14 |
| Private memory | 98 MB | 68 MB |

The real window in Rust, one run of `scripts\smoke.ps1` with 2.0 million files, without the drive that has no journal: later starts show the window after 48 ms and results after 64 ms, scrolling a page 6.3 ms.
A new file is seen after 0.1 s, a renamed or deleted one after 0.4 s. No processor time was measured at rest; with a query that matches most files on screen, 4.4% of one core.
Memory: 156 MB working set, 133 MB private.

## In Rust, on Linux

One run each of `sf bench 1000000` on a machine of GitHub (AMD EPYC 7763, 4 threads, Ubuntu 24.04), on 2026-12-30. Such machines are shared, so small differences mean nothing; the larger ones have not been looked into.

| Made-up index, 1M files | Blood | Rust |
|---|---|---|
| Load | 88 | 67 |
| Search median | 5.6 | 5.5 |
| Search p95 | 10 | 12 |
| A regular expression | 7.7 | 12 |
| Sort by size | 29 | 46 |
| Sort by path | 24 | 39 |
| Rename 1000 folders | 3.3 | 4.8 |

There, indexing `/usr/share` took 305 ms with Blood and 274 ms with Rust, and looking for a word in all `.py` files 133 and 58 ms, best of five.

## Faster engine, on Linux

Measured on 2026-12-30 on a Ryzen 7 9700X (8 cores), 32 GB RAM, Fedora 45, Linux 7.3, Blood 0.0.25: the engine before and after this change with the same benchmark,
`sf bench 1000000` and `sf bench-text`. Medians of five runs each, taken in turns, in ms, with other programs open.

| Made-up index, 1M files | Before | After |
|---|---|---|
| Build | 367 | 125 |
| Search median | 1.33 | 1.25 |
| Search p95 | 5.3 | 4.1 |
| `path:shader` | 5.4 | 4.2 |
| `path:project\report` | 1.2 | 0.76 |
| `ext:exe` | 2.1 | 1.3 |
| `ext:png;jpg;pdf` | 3.1 | 2.4 |

| Text in memory | Before | After |
|---|---|---|
| Text of 4 MB of Office XML | 18 | 4.7 |
| Looking for a word in 16 MB, as UTF-8 and UTF-16 | 6.3 | 0.59 |
| The same, only as UTF-8 | 3.1 | 0.30 |

Loading, saving, sorting by size or path, and memory did not change measurably. Reading files from the disk is not part of these numbers.

## After version 0.2.1, on Windows

Measured on 2026-12-30 on the same machine, commit cb3009f (after 0.2.1, not released), built with Blood 0.0.28. One run each of `scripts\benchmark.ps1` and `scripts\smoke.ps1`, with other
programs open, so small differences from the other tables mean nothing.

| Made-up index | Build | Save | Load | Search median | Search p95 | `path:shader` | Sort by size | Sort by path | Rename 1000 folders | Working set | Private |
|---|---|---|---|---|---|---|---|---|---|---|---|
| 100k | 14 | 1.2 | 3.2 | 0.16 | 0.52 | 0.56 | 1.0 | 1.2 | 0.7 | 11 MB | 26 MB |
| 1M | 149 | 12 | 25 | 1.4 | 4.2 | 4.7 | 13 | 14 | 2.0 | 59 MB | 99 MB |
| 5M | 937 | 60 | 150 | 7.0 | 23 | 23 | 77 | 98 | 10 | 266 MB | 400 MB |
| 10M | 2,038 | 116 | 317 | 15 | 46 | 47 | 163 | 213 | 20 | 524 MB | 763 MB |

Times in ms. The slowest query is still `path:shader`.

The real window with 1.9 million files, without the drive that has no journal: later starts show the window after 47 ms and results after 64 ms, scrolling a page 6.5 ms.
A new file is seen after 0.1 s, a renamed or deleted one after 0.4 s. No processor time was measured at rest, nor with a query that matches most files on screen.
Memory: 136 MB working set, 155 MB private.

The first index of the NTFS drive, 1.98 million files, five runs each in alternating order after one warm-up each, so with a warm disk cache, from starting the program to the saved index:

| Version | Median | Range |
|---|---|---|
| 0.2.1 | 3.64 s | 3.63 to 3.70 s |
| After 0.2.1 | 3.20 s | 3.14 to 3.37 s |

The very first warm-up run took 7.0 s. Earlier that day the one run of `smoke.ps1`, right after a build, took 21.6 s with 1.9 million files. That did not happen again; a cold disk cache is likely but was not shown.

## Version 0.2.0

Measured on 2026-12-28 on the same machine, version 0.2.0 shortly before its release, built with Blood 0.0.25, one run of `scripts\headless.ps1 ci.ps1 -Processors 0 -FullSpeed`.
It was a different day and other programs were open, so small differences from the tables below mean nothing.

| Made-up index | Build | Save | Load | Search median | Search p95 | Sort by size | Sort by path | Private memory |
|---|---|---|---|---|---|---|---|---|
| 100k | 27 | 1.8 | 3.4 | 0.18 | 0.77 | 1.1 | 1.3 | 25 MB |
| 1M | 383 | 17 | 23 | 1.3 | 5.4 | 12 | 13 | 98 MB |

Times in ms. The slowest query is still `path:`, 5.6 ms.

The real window with one NTFS drive, 1.7 million files: first index 5.9 s, later starts show the window after 47 ms and results after 60 ms, scrolling a page 7 ms.
A new file is seen after 0.1 s, a renamed or deleted one after 0.4 s. At rest it used no processor time; with a query that matches most files on screen, 3.4% of one core.
Memory: 136 MB working set, 150 MB private.

On a watched drive without a journal (a small temporary folder with a drive letter) changes showed up after 0.2 to 0.3 s. After 80 and 120 rounds of new files, searches
and renaming the program had 796 and 788 handles and 32 MB of private memory; with a folder, a file list, bold names and the date columns it stayed at 456 handles and 23.5 MB.

Terms that ask the disk, with `sf search` on the same drive (1.7 million files), the same day but at idle priority on 8 of 16 logical processors, one run each, partly cached by Windows:

| Search | Files asked | Results | Time |
|---|---|---|---|
| `ext:md content:swiftfind` | 24,180 | 50 | 15.5 s |
| `dc:today` | 1.7 million | 95,103 | 18.2 s |
| `sizedupe:` | none | 1,297,967 | 45 ms |

PDFs on that drive (123 files), peak memory with the loaded index 313 MB: `ext:pdf content:" the "` found 61 in 0.23 s. All text of 15 could not be read for certain.

## Goals

| Goal | Measured | Met |
|---|---|---|
| Warm start under 200 ms | window 45 to 66 ms, results 154 to 169 ms, 4.0 million files; after 0.2.1 47 ms and 64 ms, 1.9 million files | yes |
| Cold start under 500 ms | not measured: emptying the disk cache needs administrator rights | unknown |
| Typical search under 10 ms per 1M | median 1.4 ms (0.1.1: 1.8 ms) | yes |
| 95th percentile under 30 ms | 4.2 ms at 1M; 23 ms at 5M; 46 ms at 10M (0.1.1: 12, 62 and 133 ms) | up to 5M |
| Changes visible within 1 s | create 0.1 s, rename 0.4 s, delete 0.4 s (NTFS) | yes, NTFS only |
| Idle CPU near 0% | 0 to 0.3% of one core at rest; 0.3 to 3.4%, and once 8% in 0.1.0, with a query matching millions of files on screen | yes at rest |
| Under 75 MB per 1M files | 0.1.1 with 4.0 million files: 69 MB working set, 75 MB private. 0.2.0 with 1.71 million: 85 MB and 92 MB; why has not been looked into. After 0.2.1 with 1.91 million: 71 MB and 81 MB | 0.1.1 narrowly, since then no |
| First index under 10 s per 1M | two drives, 4.0 million files, 9.1 to 11.8 s in all, disk cache warm; the audit of 0.1.0 saw 6.4 to 18.2 s. After 0.2.1 one drive, 1.98 million files, 3.1 to 3.4 s warm; one earlier run took 21.6 s, cache unknown | yes, warm cache |

NTFS changes can take longer to appear while a drive is being indexed for the first time. Changes on drives without a
journal appeared only after F5 then. An earlier version reached 6 s for one change because a scan of such
a drive held up the journal; those scans now have their own thread.

## Synthetic indexes

`sf bench`, made-up names, one run each. Save and Load work in memory; the disk is not part of them. Since 0.1.1 one name in 16 has
letters outside ASCII and there are four more queries, so searches can't be compared with the 0.1.0 numbers. Times in ms. Memory is the `sf` process with the index loaded.

| Files | Build | Save | Load | Search median | Search p95 | Sort by size | Sort by path | Rename 1000 folders | File | Working set | Private |
|---|---|---|---|---|---|---|---|---|---|---|---|
| 100k | 25 | 1.8 | 3.2 | 0.19 | 1.5 | 4.7 | 5.8 | 0.9 | 5 MB | 11 MB | 26 MB |
| 1M | 365 | 19 | 24 | 1.8 | 12 | 57 | 65 | 3.3 | 52 MB | 59 MB | 99 MB |
| 5M | 2,810 | 92 | 144 | 8.8 | 62 | 331 | 379 | 14 | 259 MB | 266 MB | 400 MB |
| 10M | 6,812 | 185 | 318 | 18 | 133 | 706 | 859 | 32 | 518 MB | 525 MB | 764 MB |

"Build" is making the index from records in memory, without reading a disk. The slowest query is always `path:`.
The 95th percentile is over the 20 benchmark queries, two of which are `path:`, so it is close to their time.

Loading takes about 10 ms more per million files than in 0.1.0 (it was 15), because every name and every chain of folders is checked.

## The real window

`scripts\smoke.ps1`, two drives (NTFS and Btrfs), 4.0 million files, seven runs: scrolling a page 6 to 7 ms including drawing;
seven quick changes to the query 1 to 4 ms; longest wait for the window while indexing 0.7 to 9.4 ms (14 ms in the audit of 0.1.0).

Since then the script leaves out real drives without a journal unless it is given `-AllDrives`, which these numbers need to be repeated.

The script fails if a goal is missed: changes over 1 s, the window over 200 ms, idle CPU over 2%, or memory over 85 MB per million files plus 20.

## Kernel memory with WinBtrfs

Measured on 2026-12-27 on the same machine (btrfs.sys 1.9.0), one run on a Btrfs drive with 2.3 million files. Live objects with the pool tag `FMsl`,
and memory of the tags `FMsl`, `FIcs` and `FMfn` together. Other programs are part of the numbers: idle, they added about 5,000 objects in 20 s.

| Step | FMsl | Memory |
|---|---|---|
| First start, which scans the drive | +217,000 | +245 MB |
| Second start with an index 2 hours old, 40 s | +7,000 | +19 MB |
| F5 | +225,000 | +262 MB |

This memory is not the program's own and comes back only when Windows restarts. The cause is thought to be in the driver; see [ARCHITECTURE.md](ARCHITECTURE.md).

## What mattered most

- Listing folders without 8.3 names: a full scan of the NTFS drive went from about 30 s to 4 to 8 s.
- Inserting changed rows by binary search: renaming 1000 folders in 1M files went from 40 ms to about 4 ms.
- Loading through a file mapping with tight columns: private memory for 3.96M files went from 401 MB to 290 MB.

`ci.ps1` compares 100k and 1M runs with `bench\baseline.json`. The numbers in it mean something only on the machine that made them: on another processor
`benchmark.ps1` says which one the baseline is from and compares nothing.
