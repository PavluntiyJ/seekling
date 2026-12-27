# Performance

Measured on 2026-12-26 with SwiftFind 0.1.1 on one machine: Ryzen 7 9700X (8 cores), 32 GB RAM, Windows 11 Pro
build 26300. Other machines will differ. Repeat with `scripts\benchmark.ps1` and `scripts\smoke.ps1`.

## Goals

| Goal | Measured | Met |
|---|---|---|
| Warm start under 200 ms | window 45 to 66 ms, results 154 to 169 ms, 4.0 million files | yes |
| Cold start under 500 ms | not measured: emptying the disk cache needs administrator rights | unknown |
| Typical search under 10 ms per 1M | median 1.8 ms | yes |
| 95th percentile under 30 ms | 12 ms at 1M; 62 ms at 5M; 133 ms at 10M | at 1M only |
| Changes visible within 1 s | create 0.1 s, rename 0.4 s, delete 0.4 s (NTFS) | yes, NTFS only |
| Idle CPU near 0% | 0 to 0.3% of one core at rest; 0.3 to 3.4%, and once 8% in 0.1.0, with a query matching millions of files on screen | yes at rest |
| Under 75 MB per 1M files | app: 69 MB working set, 75 MB private | yes, narrowly |
| First index under 10 s per 1M | two drives, 4.0 million files, 9.1 to 11.8 s in all, disk cache warm; the audit of 0.1.0 saw 6.4 to 18.2 s | yes, warm cache |

NTFS changes can take longer to appear while a drive is being indexed for the first time. Changes on drives without a
journal appear only after F5. An earlier version reached 6 s for one change because a scan of such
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

`ci.ps1` compares 100k and 1M runs with `bench\baseline.json`, which only means something on the machine that made it.
