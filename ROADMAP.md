# Roadmap

Done: feasibility, search engine, reliable indexing, native window, optimization, local release (0.1.0),
fixes from an independent audit (0.1.1).

Worth doing next, most useful first:

1. Watch drives without a journal (`ReadDirectoryChangesW`), instead of scanning every 30 minutes.
2. A quicker recovery when the journal was overwritten while the app was closed, instead of a full scan.
3. Faster `path:` searches above 5 million files, where they take about 60 ms.
4. Dark menus, live submenus in "More options", and drag and drop to other programs.
5. An accessibility pass with Narrator. Names, the status and the chosen filter are exposed (0.1.1), but nobody has listened to it. The contrast themes have not been tried either.
6. A code-signing certificate, so that SmartScreen trusts the download.
7. Indexing chosen folders and network drives.

Exists but not used by the app: reading the MFT directly. `sf index` does it when run as administrator.
It has unit tests on made-up records but has never run on a real drive, because that needs elevation. The normal scan
already meets the 10 seconds per million files goal, so the app does not ask for it.
