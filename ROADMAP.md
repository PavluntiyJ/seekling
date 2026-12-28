# Roadmap

Done: feasibility, search engine, reliable indexing, native window, optimization, local release (0.1.0),
fixes from an independent audit (0.1.1), working with files in the list, watched drives, hidden folders, saved searches,
contents (Office, OpenDocument, EPUB and PDF), duplicates, network drives, single folders, `.efu` file lists, created and
accessed columns, bold matches and more search words (0.2.0).

Worth doing next, most useful first:

1. A quicker recovery when the journal was overwritten while the app was closed, instead of a full scan.
2. Faster `path:` searches above 5 million files, where they take about 60 ms.
3. Dark menus, and live submenus in "More options".
4. An accessibility pass with Narrator. Names, the status and the chosen filter are exposed (0.1.1), but nobody has listened to it. The contrast themes have not been tried either.
5. A code-signing certificate, so that SmartScreen trusts the download.
6. `sf` asking the running program instead of loading an index of its own.
7. Text in `.doc` and `.xls`, in archives, and in PDFs that use LZW.

For a later release: find out why building an index takes about 40% longer since the merge of `perf/search` (median 437 ms before,
607 ms after, 1 million made-up rows, 8 runs each, Ryzen 7 9700X, Blood 0.0.23). That merge did not change the build
code. Leaving out its new calls to `sort_names` and `cmp_fold`, or inlining `cmp_fold`, did not help. Next: time
sorting and linking parents apart, and try without `fold_into`, `mark_folders` and `locate_hit`.

Exists but not used by the app: reading the MFT directly. `sf index` does it when run as administrator.
It has unit tests on made-up records but has never run on a real drive, because that needs elevation. The normal scan
already meets the 10 seconds per million files goal, so the app does not ask for it.
