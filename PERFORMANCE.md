# Performance

Measured on 2026-12-26 with SwiftFind 0.1.0 on one machine: Ryzen 7 9700X (8 cores), 32 GB RAM, Windows 11 Pro
build 26300. Other machines will differ. Repeat with `scripts\benchmark.ps1` and `scripts\smoke.ps1`.

## Goals

| Goal | Measured | Met |
|---|---|---|
| Warm start under 200 ms | window 39 to 59 ms, results 107 to 122 ms, 3.96 million files | yes |
| Cold start under 500 ms | not measured: emptying the disk cache needs administrator rights | unknown |
| Typical search under 10 ms per 1M | median 1.4 ms | yes |
| 95th percentile under 30 ms | 7.9 ms at 1M; 46 ms at 5M; 100 ms at 10M | at 1M only |
| Changes visible within 1 s | create 0.1 s, rename 0.4 s, delete 0.4 s (NTFS) | yes, NTFS only |
| Idle CPU near 0% | 0% hidden; 0 to 8% of one core with a query matching very many files on screen | partly |
| Under 75 MB per 1M files | app: 68 MB working set, 73 MB private | yes, narrowly |
| First index under 10 s per 1M | two drives, 3.96 million files, 8.8 to 10.8 s in all, disk cache warm | yes, warm cache |

NTFS changes can take longer to appear while a drive is being indexed for the first time. Drives without a
journal are only scanned every 30 minutes. An earlier version reached 6 s for one change because a scan of such
a drive held up the journal; those scans now have their own thread.

## Synthetic indexes

`sf bench`, made-up names, one run each. Times in ms. Memory is the `sf` process with the index loaded.

| Files | Build | Save | Load | Search median | Search p95 | Sort by size | Sort by path | Rename 1000 folders | File | Working set | Private |
|---|---|---|---|---|---|---|---|---|---|---|---|
| 100k | 32 | 3.0 | 2.2 | 0.17 | 1.0 | 4.7 | 5.6 | 0.9 | 5 MB | 11 MB | 26 MB |
| 1M | 478 | 18 | 15 | 1.4 | 7.9 | 56 | 66 | 3.2 | 50 MB | 58 MB | 100 MB |
| 5M | 3,652 | 94 | 82 | 7.4 | 46 | 327 | 417 | 15 | 252 MB | 259 MB | 400 MB |
| 10M | 8,728 | 180 | 189 | 15 | 100 | 709 | 902 | 30 | 504 MB | 511 MB | 763 MB |

"Build" is making the index from records in memory, without reading a disk. The slowest query is always `path:`.
The 95th percentile is over the 16 benchmark queries, so it is close to that one query's time.

## The real window

`scripts\smoke.ps1`, two drives (NTFS and Btrfs), 3.96 million files: scrolling a page 6 ms including drawing;
seven quick changes to the query 7 ms; longest wait for the window while indexing 0.7 ms.

## What mattered most

- Listing folders without 8.3 names: a full scan of the NTFS drive went from about 30 s to 4 to 8 s.
- Inserting changed rows by binary search: renaming 1000 folders in 1M files went from 40 ms to about 4 ms.
- Loading through a file mapping with tight columns: private memory for 3.96M files went from 401 MB to 290 MB.

`ci.ps1` compares 100k and 1M runs with `bench\baseline.json`, which only means something on the machine that made it.
