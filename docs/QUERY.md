# Searching

Results update as you type. Capitals matter only after `case:`.

| You type | It finds |
|---|---|
| `report` | names that contain `report` |
| `annual report` | names that contain both words, in any order |
| `"annual report"` | names that contain exactly this text |
| `report.pdf` | names that contain `report.pdf` |
| `exact:report.pdf` | only names that are exactly this; `wfn:` and `wholefilename:` are the same |
| `startwith:img`, `endwith:.bak` | names that start or end with this text |
| `ww:art` or `wholeword:art` | names with this as a word of its own, so not `start` |
| `case:README` | names that contain `README` with exactly these capitals; `*` and `?` are ordinary characters here |
| `*.zip`, `img_??.png` | whole names, where `*` is any text and `?` is one character |
| `a \| b` | names with either |
| `!tmp`, `!ext:tmp` | everything without it |
| `<a \| b> c` | groups: `c` together with `a` or `b` |

| Filter | Example | Notes |
|---|---|---|
| `ext:` | `ext:png;jpg;webp` | files only |
| `audio:`, `video:`, `pic:` or `image:`, `doc:`, `zip:`, `exe:` | `video:holiday` | files with the usual extensions of that kind, the same as the filter buttons; alone they list them all |
| `file:` or `files:` | `file:notes` | only files; `file:` alone lists them all |
| `folder:` or `folders:` | `folder:projects` | only folders |
| `name:` | `name:report` | the name only, which is what a word without a filter does too; useful for a word with `\` in it |
| `path:` | `path:downloads`, `path:src/main` | anywhere in the full path; `/` and `\` are the same |
| `infolder:` | `infolder:C:\src`, `infolder:src` | everything below the folder, at any depth. Give whole folder names (`src`, `proj\src` or `C:\src`): `src` is not `src_backup` or `mysrc` |
| `parent:` | `parent:C:\src` | only what is directly in the folder |
| `parents:` | `parents:2`, `parents:>10` | how many folders something is in |
| `root:` | `root: folder:` | what is at the top of a drive, folder index or file list |
| `empty:` | `empty:` | folders with nothing in them |
| `len:` | `len:>20`, `len:5..12` | length of the file name in characters |
| `attrib:` or `attributes:` | `attrib:H`, `attrib:D!H` | `D` folder, `H` hidden, `S` system, `L` link; `!` or `-` before one that must not be set |
| `filelist:` | `filelist:a.txt;b*.txt` | any of these names; `*` and `?` work, and an entry with `\` is compared with the full path |
| `filelistfilename:` | `filelistfilename:backup` | only from `.efu` lists whose file has this in its name |
| `count:` | `count:50` | at most this many results |
| `runcount:` | `runcount:`, `runcount:>5`, `runcount:2..9` | opened from the list of this program at all, or that often. Only in the window, not in `sf`. Added after 0.2.1 |
| `size:` | `size:>1gb`, `size:10kb..2mb`, `size:1mb`, `size:huge` | units b, kb, mb, gb, tb of 1024, or k, m, g, t; `1mb` means 1 MB up to just under 2 MB, and `1.5mb` up to just under 1.6 MB. In words: `empty`, `tiny` (to 10 KB), `small` (100 KB), `medium` (1 MB), `large` (16 MB), `huge` (128 MB), `gigantic`. Folders never match |
| `dm:` or `date:` | `dm:today`, `dm:yesterday`, `dm:2026`, `dm:2026-01..2026-03`, `dm:>=2026-12-01` | when the file was last modified, in local time; files without a known date never match |
| `regex:` | `regex:^main.*\.md$` | matched against the name; ends at a space, so put quotes around a pattern with spaces |
| `dupe:`, `sizedupe:`, `dmdupe:`, `namepartdupe:`, `attribdupe:` | `dupe: ext:jpg`, `dupe: sizedupe:` | files that share their name, size, date, name without the extension, or attributes with another file that the rest of the search finds; with several of these words, all of them. Hard links count as files of their own |
| `content:` | `ext:md content:"to do"` | files with this text in them; see below |
| `dc:`, `da:` | `dc:today`, `da:<2024` | created, last read; dates as for `dm:`. Windows writes down the last reading only now and then |

Characters that mean something can be written out, and then mean only themselves: `&quot:` `"`, `&apos:` `'`, `&amp:` `&`, `&lt:` `<`, `&gt:` `>`, `&sp:` a space, `&vert:` `|`,
`&excl:` `!`, `&#60:` by number and `&#x3c:` by hexadecimal number. The `&` can be left out before the first five and before `#`. Not in quotes.

## Asking the disk

The index knows names, sizes and the dates of the last change. For `content:`, `dc:` and `da:` the program asks the disk about every file that passes the rest of the
search. So put something with them that leaves few files, such as `ext:` or `path:`.

- `content:` finds text in any case, written as UTF-8, as UTF-16LE (little-endian), in the code page of the system, in Windows-1251, or in the Western code page where the system uses UTF-8. It does not try UTF-16BE; use `utf16becontent:` for that.
- `utf8content:`, `utf16content:` or `utf16lecontent:` (UTF-16LE), `utf16becontent:` and `ansicontent:` look for the text in that encoding only, in the bytes as they are on the disk, also in documents.
- In `.docx`, `.docm`, `.dotx`, `.dotm`, `.xlsx`, `.xlsm`, `.xltx`, `.pptx`, `.pptm`, `.ppsx`, `.potx`, `.odt`, `.ods`, `.odp` and `.epub` files it looks at the text and not at the packed bytes. White space counts as one space. A document with a part over 32 MB packed or 128 MB unpacked, or with more than 512 MB of text, is not read.
- In `.pdf` it reads the text page by page, also in drawings used on a page. Not read are files over 64 MB, locked ones, and scanned pages, which are pictures. Some files don't say which letters their shapes stand for; if text is missing for such a reason and the search finds nothing in the rest, the file is in no result, with or without `!`.
- Text in the older binary `.doc` and `.xls`, and in archives such as `.zip`, is not found.
- It reads at most 100,000 files for one search, and says so if there are more. Files that are only in a cloud are left out, because reading would download them. So are symbolic links; the file they lead to is found by itself.
- In `sf`, `content:`, `dc:` and `da:` leave out files on network drives and servers unless `--network` comes before the index file.
- A file that can't be read is in no result, with or without `!`.
- The reading starts when you stop typing for a moment, and stops as soon as you go on. The results are not refreshed when files change; search again for that.
- These words and `dupe:` can't be combined with `|`, and not stand in a group after `!`.

## Filters of your own

Type `work:=path:projects !ext:tmp` and press Ctrl+H (Ctrl+D on Linux) to keep it. From then on `work:` stands for that search: `work: report`, `!work:`. `work:=` with nothing after it and
the same key takes it away. Names have 2 to 20 letters, digits, `-` or `_`. In `settings.ini` they are the `filter=` lines.

## More rules

A term that contains `\`, such as `src\main`, searches full paths like `path:` does. `*` and `?` are not
wildcards there or after `path:`.

- `count:` cuts the list after sorting, and always counts for the whole search. It can't have `!` before it.
- A space means "and" and binds tighter than `|`: `a b | c` is `<a b> | c`.
- Quotes switch off `*`, `?`, `|`, `>` and spaces inside them: `"a*"*.txt` finds names that start with `a*`.
- `>` closes a group, so inside `<...>` write `size:` comparisons as usual; only a `>` after a word ends the group.
- A pattern may contain `|` anywhere, and `>` outside `<...>`. Inside `<...>`, put quotes around a pattern with `>`: `<regex:"(?<x>a)" | b>`.
- A mistake shows in the status bar and leaves nothing listed until it is fixed.
- A query can have up to 128 terms and 32 levels of nesting. A filter button counts as a term.

## Saved and recent searches

Ctrl+H, or Ctrl+D on Linux, saves the search in the box, forgets it again, and brings back a saved or recent one. Up to 50 are saved, as `saved=` lines in
`settings.ini`. A search counts as recent once you opened, showed or copied one of its results; the last 20 are kept in memory only and are gone when
the program ends.
