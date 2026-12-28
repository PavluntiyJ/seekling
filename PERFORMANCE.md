# Performance

Unless a section says otherwise, measured on 2026-12-26 with version 0.1.1 (then called SwiftFind) on one machine: Ryzen 7 9700X (8 cores), 32 GB RAM, Windows 11 Pro
build 26300. Other machines will differ. Repeat with `scripts\benchmark.ps1` and `scripts\smoke.ps1`.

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

## Next to Everything

`scripts\compare.ps1` on 2026-12-28, same machine, Everything 1.4.1.1032 with its service, drive C: only, second of two runs. Each search 15 times with another one in between; medians in ms.
This is not an equal match:

- The times were measured in different ways. Everything's is timed from outside, from sending the search over its IPC to getting the first 50 results back.
  Seekling's is the one in its status bar, which does not include that round trip.
- Everything also has the files that only administrators may see, so it has more files: 1.93 million against 1.71 million (13% more), and more under `C:\Windows`.
- Everything came first, so some of the drive may have been cached for Seekling.
- Only Everything 1.4 was measured.

Everything used less private memory for each file, was faster at `ext:exe`, and covers more of the drive.

| Search | Seekling | Results | Everything | Results |
|---|---|---|---|---|
| `e` | 4.2 | 1,207,212 | 5.5 | 1,365,277 |
| `re` | 2.1 | 225,785 | 9.6 | 271,184 |
| `report` | 1.2 | 1,880 | 11.0 | 2,537 |
| `zzzzqq` | 0.7 | 0 | 9.5 | 0 |
| `ext:exe` | 2.5 | 8,873 | 1.6 | 11,589 |
| `*.zip` | 1.2 | 339 | 2.0 | 340 |
| `regex:^main.*\.md$` | 2.1 | 6 | 32 | 6 |
| `size:>1gb` | 1.1 | 39 | 1.5 | 40 |
| `path:windows` | 8.7 | 413,364 | 44 | 638,886 |

| | Seekling | Everything |
|---|---|---|
| First index, two runs | 4.4 s, 3.0 s | 12.2 s, 8.6 s |
| Ready with a saved index | 0.13 s | 0.30 s |
| Private memory, working set | 158 MB, 145 MB | 171 MB, 182 MB |
| Files | 1.71 million | 1.93 million |
| Private memory for each million files | about 92 MB | about 89 MB |

## Goals

| Goal | Measured | Met |
|---|---|---|
| Warm start under 200 ms | window 45 to 66 ms, results 154 to 169 ms, 4.0 million files | yes |
| Cold start under 500 ms | not measured: emptying the disk cache needs administrator rights | unknown |
| Typical search under 10 ms per 1M | median 1.8 ms | yes |
| 95th percentile under 30 ms | 12 ms at 1M; 62 ms at 5M; 133 ms at 10M | at 1M only |
| Changes visible within 1 s | create 0.1 s, rename 0.4 s, delete 0.4 s (NTFS) | yes, NTFS only |
| Idle CPU near 0% | 0 to 0.3% of one core at rest; 0.3 to 3.4%, and once 8% in 0.1.0, with a query matching millions of files on screen | yes at rest |
| Under 75 MB per 1M files | 0.1.1 with 4.0 million files: 69 MB working set, 75 MB private. 0.2.0 with 1.71 million: 85 MB and 92 MB; why has not been looked into | 0.1.1 narrowly, 0.2.0 no |
| First index under 10 s per 1M | two drives, 4.0 million files, 9.1 to 11.8 s in all, disk cache warm; the audit of 0.1.0 saw 6.4 to 18.2 s | yes, warm cache |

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
