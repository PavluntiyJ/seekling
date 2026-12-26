# Searching

Results update as you type. Case never matters. This is SwiftFind's own syntax: it looks like
Everything's, but it is not fully compatible with it.

| You type | It finds |
|---|---|
| `report` | names that contain `report` |
| `annual report` | names that contain both words, in any order |
| `"annual report"` | names that contain exactly this text |
| `report.pdf` | names that contain `report.pdf` |
| `exact:report.pdf` | only files named `report.pdf` |
| `*.zip`, `img_??.png` | whole names, where `*` is any text and `?` is one character |
| `a \| b` | names with either |
| `!tmp`, `!ext:tmp` | everything without it |
| `<a \| b> c` | groups: `c` together with `a` or `b` |

| Filter | Example | Notes |
|---|---|---|
| `ext:` | `ext:png;jpg;webp` | files only |
| `file:` or `files:` | `file:notes` | only files; `file:` alone lists them all |
| `folder:` or `folders:` | `folder:projects` | only folders |
| `path:` | `path:downloads`, `path:src/main` | anywhere in the full path; `/` and `\` are the same |
| `size:` | `size:>1gb`, `size:10kb..2mb`, `size:1mb` | units b, kb, mb, gb, tb of 1024; `1mb` means 1 MB up to just under 2 MB, and `1.5mb` up to just under 1.6 MB; folders never match |
| `dm:` or `date:` | `dm:today`, `dm:yesterday`, `dm:2026`, `dm:2026-01..2026-03`, `dm:>=2026-12-01` | when the file was last modified, in local time; files without a known date never match |
| `regex:` | `regex:^main.*\.md$` | matched against the name; ends at a space, so put quotes around a pattern with spaces |

A term that contains `\`, such as `src\main`, searches full paths like `path:` does. `*` and `?` are not
wildcards there or after `path:`.

- A space means "and" and binds tighter than `|`: `a b | c` is `<a b> | c`.
- Quotes switch off `*`, `?`, `|`, `>` and spaces.
- `>` closes a group, so inside `<...>` write `size:` comparisons as usual; only a `>` after a word ends the group.
- A pattern may contain `|` anywhere, and `>` outside `<...>`. Inside `<...>`, put quotes around a pattern with `>`: `<regex:"(?<x>a)" | b>`.
- A mistake shows in the status bar and leaves nothing listed until it is fixed.
- A query can have up to 128 terms and 32 levels of nesting. A filter button counts as a term.

File contents are never read or searched.
