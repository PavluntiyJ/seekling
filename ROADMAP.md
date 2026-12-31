# Roadmap

Done: feasibility, search engine, reliable indexing, native window, optimization, local release (0.1.0),
fixes from an independent audit (0.1.1), working with files in the list, watched drives, hidden folders, saved searches,
contents (Office, OpenDocument, EPUB and PDF), duplicates, network drives, single folders, `.efu` file lists, created and
accessed columns, bold matches and more search words (0.2.0), Linux, the move to Rust, and counts of opened files (0.3.0).

Worth doing next, most useful first:

1. A quicker recovery when the journal was overwritten while the app was closed, instead of a full scan.
2. Faster `path:` searches above 5 million files, where they take about 60 ms.
3. Dark menus, and live submenus in "More options".
4. An accessibility pass with Narrator. Names, the status and the chosen filter are exposed (0.1.1), but nobody has listened to it. The contrast themes have not been tried either.
5. A code-signing certificate, so that SmartScreen trusts the download.
6. `sf` asking the running program instead of loading an index of its own.
7. Text in `.doc` and `.xls`, in archives, and in PDFs that use LZW.

Exists but not used by the app: reading the MFT directly. `sf index` does it when run as administrator.
It has unit tests on made-up records but has never run on a real drive, because that needs elevation. The normal scan
already meets the 10 seconds per million files goal, so the app does not ask for it.
