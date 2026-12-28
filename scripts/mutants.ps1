<#
.SYNOPSIS
Puts one bug at a time into a copy of the source and checks that the tests notice.
.DESCRIPTION
The copies are under build\mutants; the real source is never changed. Fails if a bug goes unnoticed, or
if the code a bug goes into has changed so that it no longer fits.
.PARAMETER Only
Numbers of the bugs to try, such as '3,7'. All of them by default.
.PARAMETER Jobs
How many to run at once.
#>
param([string]$Only, [int]$Jobs = 8)
. "$PSScriptRoot\common.ps1"
Assert-Toolchain
$ix = 'src\engine\index.blood'; $file = 'src\engine\file.blood'; $q = 'src\engine\query.blood'
$s = 'src\engine\search.blood'; $mft = 'src\engine\ntfs.blood'; $vol = 'src\native\volume.blood'; $wa = 'src\native\watch.blood'
$fo = 'src\engine\follow.blood'; $hi = 'src\engine\hide.blood'
$pdf = 'src\engine\pdf.blood'; $efu = 'src\engine\filelist.blood'; $work = 'src\app\work.blood'
# File, suite, what the bug is, the code, and what it becomes.
$all = @(
    , @($ix, 'engine', 'files can be parents at first', 'if ix.flags[i] & F_DIR != 0 { table[ix.rec[i].to_u64()] = i.to_u32() }', 'table[ix.rec[i].to_u64()] = i.to_u32()')
    , @($ix, 'engine', 'a reused record keeps the old rows', 'if ix.seq[k.to_u64()] != rows[0].seq || ', 'if ')
    , @($ix, 'engine', 'new rows are merged unsorted', 'ix.sort_names(mut fresh)', 'let _ = fresh.len()')
    , @($ix, 'engine', 'compacting loses the journal position', 'out.next_usn = ix.next_usn', 'out.next_usn = 0')
    , @($file, 'engine', 'a row may be its own parent', ' && parent[i].to_u64() != i), "bad parent"', '), "bad parent"')
    , @($file, 'engine', 'dead rows are loaded', 'need(flags[i] & F_DEAD == 0,', 'need(true,')
    , @($file, 'engine', 'unsorted records are loaded', 'need(i == 0 || rec[i - 1] <= rec[i],', 'need(true,')
    , @($file, 'engine', 'a row may be listed twice', ' && seen[order[i].to_u64()] == 0', '')
    , @($q, 'engine', 'a kilobyte is 1000 bytes', 'const KB: u64 = 1024', 'const KB: u64 = 1000')
    , @($q, 'engine', 'size:> includes the size', 'if op == ">" { return (v + 1, std.u64.MAX) }', 'if op == ">" { return (v, std.u64.MAX) }')
    , @($q, 'engine', 'yesterday is today', 'return ((today - 1) * 86400, today * 86400)', 'return (today * 86400, (today + 1) * 86400)')
    , @($q, 'engine', 'quoted stars are wildcards', 'if wild && !quoted {', 'if wild {')
    , @($s, 'engine', 'size: finds folders', '.Size { lo, hi } => !ix.is_dir(i) && ', '.Size { lo, hi } => ')
    , @($s, 'engine', 'ext: finds folders', '.Ext(list) => !ix.is_dir(i) && if', '.Ext(list) => if')
    , @($s, 'engine', 'results never refresh', 'if rows.len() > 4096 { return true }', 'return false')
    , @($mft, 'engine', 'short names are listed', ' && v[65] != 2 {', ' {')
    , @($mft, 'engine', 'times are an hour off', '(s - 11_644_473_600).to_u32()', '(s - 11_644_473_600 + 3600).to_u32()')
    , @($vol, 'native', 'links to folders are followed', 'if is_dir && !link {', 'if is_dir {')
    , @('src\app\core.blood', 'app', 'the tray setting is ignored', '{ s.tray = val == "1" }', '{ s.tray = false }')
    , @('src\app\work.blood', 'app', 'descending order is ignored', 'if a.desc { out.rows.reverse() }', 'let _ = a.desc')
    , @($ix, 'engine', 'files can be parents later', 'if ix.is_dir(i.to_u64()) { return .Some(i) }', 'return .Some(i)')
    , @($ix, 'engine', 'deleted folders leave their files', '    sweep(mut ix, moved, mut hits)', '    let _ = moved.len()')
    , @($ix, 'engine', 'unreachable rows stay', '    prune(mut ix)', '    let _ = ix.len()')
    , @($ix, 'engine', 'earlier changes to a record count too', '.Gone(rec) => if last.lookup(rec) == .Some(i.to_u32()) {', '.Gone(rec) => if last.contains(rec) {')
    , @($file, 'engine', 'loops of folders are loaded', 'need(deep != LOOSE,', 'need(true,')
    , @($file, 'engine', 'names are not checked', 'need(names_fit(ix),', 'need(true,')
    , @($file, 'engine', 'files are loaded as parents', 'need(parent[i] == NONE || flags[parent[i].to_u64()] & F_DIR != 0,', 'need(true,')
    , @($mft, 'engine', 'cluster runs have no limit', ' || lcn.to_u64() > MAX_CLUSTERS || len == 0 || len > MAX_CLUSTERS', ' || len == 0')
    , @($mft, 'engine', 'files named in extensions are lost', 'm.nameless.insert(rec, Base { seq, flags, size, mtime })', 'let _ = mtime')
    , @($q, 'engine', '> never ends a pattern', 'word(mut p, false, p.groups > 0)', 'word(mut p, false, false)')
    , @($q, 'engine', '> always ends a pattern', 'word(mut p, false, p.groups > 0)', 'word(mut p, false, true)')
    , @($q, 'engine', 'unknown dates are in ranges', '(std.num.max(lo, 1), hi)', '(lo, hi)')
    , @($q, 'engine', 'names with half a surrogate stay as they are', 't[at] == 0xED', 't[at] == 0xEE')
    , @($s, 'engine', 'the Kelvin sign is missed', "b == 'i' || b == 'k'", "b == 'i'")
    , @($s, 'engine', 'the dotted I is missed', "b == 'i' || b == 'k'", "b == 'k'")
    , @($s, 'engine', 'endings compare only ASCII', 'if ix.flags[i] & F_WIDE != 0 { fold_into(ix.name(i), mut buf); ends(buf, tail) } else { ends(ix.name(i), tail) }', 'ends(ix.name(i), tail)')
    , @($s, 'engine', 'a changed size is not noticed', '.Size { .. } | .Date { .. } => true,', '.Size { .. } | .Date { .. } => want == false,')
    , @($ix, 'engine', 'taken records keep the old file', '.Taken { rec, seq } => if last.lookup(rec) == .Some(i.to_u32()) {', '.Taken { rec, seq } => if last.lookup(rec) == .None && seq == 0 {')
    , @($vol, 'native', 'a lookup that fails is forgotten', 'out.push(resolve(h, t, mut scratch) ?? engine.Change.Taken { rec: t.rec, seq: t.seq })', 'if resolve(h, t, mut scratch) is .Some(c) { out.push(c.clone()) }')
    , @($vol, 'native', 'a lookup never stops', 'if stop.load(.Relaxed) != 0 { break }', 'let _ = stop.load(.Relaxed)')
    , @('src\native\win32.blood', 'native', 'dates are in UTC', 'if lo <= 1 { lo } else { to_utc(lo, offset) }', 'lo')
    , @('src\app\core.blood', 'app', 'any path is opened', 'if path.byte(2) == 92 { .Some(path.clone()) } else { .None }', '.Some(path.clone())')
    , @('src\app\work.blood', 'app', 'drives without a journal are scanned unasked', 'else { rebuild || (rescan && !live) }', 'else { rebuild || !live }')
    , @('src\app\work.blood', 'app', 'F5 does nothing', 'else { rebuild || (rescan && !live) }', 'else { rebuild }')
    , @('src\app\work.blood', 'app', 'F5 scans every drive', 'else { rebuild || (rescan && !live) }', 'else { rebuild || rescan }')
    , @('src\app\work.blood', 'app', 'a lost journal asks for no rebuild', '{ live == (journal == 0) }', '{ live && journal == 0 }')
    , @('src\app\work.blood', 'app', 'an index without a journal is never good', '{ live == (journal == 0) }', '{ journal == 0 || !live }')
    , @('src\app\work.blood', 'app', 'the index of another drive is taken', 'if ix.serial == serial && root', 'if root')
    , @('src\app\work.blood', 'app', 'the index of another letter is taken', ' && std.text.from_utf8_lossy(ix.name(root.to_u64())) == label {', ' {')
    , @('src\app\work.blood', 'app', 'costly drives are scanned without a yes', 'if costly { agreed }', 'if costly { agreed || rescan || rebuild }')
    , @('src\app\core.blood', 'app', 'parts of a path are not looked at', 'if !plain_parts(path, 3) { return .None }', 'let _ = plain_parts(path, 3)')
    , @('src\app\core.blood', 'app', 'names that start with a dot are refused', 'path.byte(i - 1) == ''.''', '(path.byte(i - 1) == ''.'' || path.byte(from) == ''.'')')
    , @('src\app\core.blood', 'app', 'a dot at the end of a name is let through', 'path.byte(i - 1) == ''.'' || ', '')
    , @('src\app\core.blood', 'app', 'a space at the end of a name is let through', ' || path.byte(i - 1) == '' ''', '')
    , @('src\app\core.blood', 'app', 'any column number sorts', 'if col < 0 || col >= 7 { return .None }', 'let _ = col')
    , @('src\app\core.blood', 'app', 'kinds of file grow without end', 'if kinds.len() >= MAX_KINDS { kinds.clear() }', 'let _ = kinds.len()')
    , @('src\app\core.blood', 'app', 'the focused row is not looked for', 'if focus != std.u64.MAX { may[(focus >> 6) & 1023] |= 1u64 << (focus & 63) }', 'let _ = focus')
    , @('src\app\ui.blood', 'app', 'deleted rows are still looked for', 'v < db.vols.len() && r < db.vols[v].ix.len() && db.vols[v].ix.is_dead(r)', 'let _ = v + r; false')
    , @('src\app\ui.blood', 'app', 'a row of another generation is taken for gone', 'if db.gen != gen { return false }', 'let _ = gen')
    , @($ix, 'engine', 'folders that trade places do not wait', 'if r.flags & F_DIR != 0 && below_itself(ix, moved, r.rec, up) { return false }', 'if false { return false }')
    , @($ix, 'engine', 'folders can be hung below themselves', 'if up != NONE && flags & F_DIR != 0 && below_itself(ix, moved, row.rec, up) {', 'if up != NONE && flags & F_DIR != 0 && false && below_itself(ix, moved, row.rec, up) {')
    , @($ix, 'engine', 'hard links in a renamed folder are made anew', 'if current(moved, ix.parent[i.to_u64()]) == up &&', 'if ix.parent[i.to_u64()] == up &&')
    , @($ix, 'engine', 'rows have no limit', 'rows < 0xFFFF_FFF0 && names', 'rows >= 0 && names')
    , @($file, 'engine', 'names of dots are loaded', 'if ix.name(i).len() == 0 || dot_name(ix.name(i)) {', 'if ix.name(i).len() == 0 {')
    , @($file, 'engine', 'empty names are loaded', 'if ix.name(i).len() == 0 || dot_name(ix.name(i)) {', 'if dot_name(ix.name(i)) {')
    , @($mft, 'engine', 'names of dots are read from the MFT', 'if engine.dot_name(name) {', 'if false {')
    , @($mft, 'engine', 'a short MFT attribute is read past its end', 'if len < 64 { return .None }', 'if len < 24 { return .None }')
    , @($vol, 'native', 'a swapped folder is followed', 'let how: u32 = if dir.follow { BACKUP } else { BACKUP | 0x0020_0000 }', 'let how: u32 = BACKUP')
    , @($vol, 'native', 'one folder is listed under two names', 'if !w.seen.insert(id) { return true }', 'let _ = w.seen.insert(id)')
    , @($vol, 'native', 'a reparse point without a tag is entered', '(tag == 0 || tag & 0x2000_0000 != 0)', 'tag & 0x2000_0000 != 0')
    , @($vol, 'native', 'a cloud folder is not opened', 'follow: found.rows.flags[k] & engine.F_REPARSE != 0 })', 'follow: false })')
    , @($vol, 'native', 'the scan goes past the depth limit', 'depth < engine.MAX_DEPTH && ', '')
    , @($vol, 'native', 'wide levels take paths from the wrong folder', 'level[from + i]', 'level[i]')
    , @($vol, 'native', 'container layers are entered', 'if is_layers(path.view_of()) { continue }', 'let _ = is_layers(path.view_of())')
    , @($vol, 'native', 'an odd name length is read', 'len % 2 != 0 || ', '')
    , @('src\app\work.blood', 'app', 'Btrfs counts as native', 'f == "exfat")', 'f == "exfat" || f == "btrfs")')
    , @('src\app\work.blood', 'app', 'experimental drives need no include', '(!foreign(fs) || include.contains(label))', 'true')
    , @('src\app\work.blood', 'app', 'a yes scans every experimental drive', 'y.label == drives[i].label && y.serial == drives[i].serial', 'y.serial > 0')
    , @('src\app\work.blood', 'app', 'ticking scans despite an index', ' && !(y.first && indexed)', '')
    , @('src\app\work.blood', 'app', 'unticking keeps the yes', 'm.yes.retain { y => !off.contains(y.label) }', 'let _ = off.len()')
    , @('src\app\core.blood', 'app', 'include is not saved', '\ninclude=$include\n', '\n')
    , @('src\app\work.blood', 'app', 'leaving out stops nothing', 'if off.contains(m.busy[0]) { fast.store(1, .Release) }', 'let _ = fast.load(.Relaxed)')
    , @('src\app\work.blood', 'app', 'a newer index is replaced', ' && !(std.sys.Fs.exists(new) ?? true)', '')
    , @('src\app\work.blood', 'app', 'the other thread''s volume is dropped', 'v.slow != slow || !gone.contains(v.label)', '!gone.contains(v.label) || (slow && !slow)')
    , @('src\app\main.blood', 'app', 'relative paths stay relative', 'if n == 0 || n >= 32768 { return path.clone() }', 'if n < 32768 { return path.clone() }')
    , @('src\app\work.blood', 'app', 'visible makes no difference', 'if visible { room / 8 * 7 } else { room / 2 }', 'if visible { room / 2 } else { room / 2 }')
    , @('src\app\work.blood', 'app', 'a failed load is tried every round', 'if back is .None { d.untidy = true }', 'let _ = back is .None')
    , @($q, 'engine', 'an owned ASCII buffer keeps its capitals', 'for i in 0..t.len() { t[i] = fold(t[i]) }', 'let _ = t.len()')
    , @($q, 'engine', 'a leading star is left in an ending', 'for i in 1..t.len() { t[i - 1] = t[i] }', 'let _ = t.len()')
    , @($mft, 'engine', 'wide names are cut to their low bytes', 'if u >= 128 { break true }', 'if u >= 128 { break false }')
    , @($mft, 'engine', 'wide names keep zeros after non-ASCII', "if u == 0 { return .None }`n        units.push(u)", 'units.push(u)')
    , @($s, 'engine', 'sorting looks at the low digits only', 'for d in 0..6u64 {', 'for d in 0..1u64 {')
    , @($fo, 'engine', 'a report is read past its end', 'if len > d.len() - at - 12 { break }', 'let _ = len')
    , @($fo, 'engine', 'any removal is half of a move', ' && last_name(moves[k - 1].0) == last_name(e.path) {', ' {')
    , @($fo, 'engine', 'files changed in a folder that moved are lost', 'if around.contains(from) { carry(mut touched, mut around, from, e.path) }', 'let _ = around.len()')
    , @($fo, 'engine', 'a removed folder keeps its old files', 'moves.push((e.path.clone(), ""))', 'if lost { moves.push((e.path.clone(), "")) }')
    , @($hi, 'engine', 'hidden folders are shown', 'found[i] &= ~bits[i]', 'let _ = found[i]')
    , @($hi, 'engine', 'a path hides every folder of that name', 'if path.view_of().eq(want) { return true }', 'if path.len() > 0 { return true }')
    , @($hi, 'engine', 'new files in a hidden folder are shown', '(up != NONE && is_hidden(bits, up.to_u64())) || ', '')
    , @($wa, 'native', 'a full buffer goes unnoticed', 'if got == 0 { s.missed = true }', 'if got == 0 { s.missed = false }')
    , @($wa, 'native', 'a name in other capitals is the same file', 'if !name.eq(std.bytes.of_str(last)) { return .Gone }', 'let _ = name.len() + last.len()')
    , @($wa, 'native', 'USB drives are watched', 'bus == 7 || ', '')
    , @('src\app\work.blood', 'app', 'files in hidden folders refresh the results', 'rows.retain { r => !engine.is_hidden(cut, r.to_u64()) }', 'let _ = cut.len()')
    , @('src\app\work.blood', 'app', 'searches show hidden folders', 'engine.leave_hidden(mut bits, d.vols[i].cut)', 'let _ = bits.len()')
    , @('src\app\work.blood', 'app', 'what the program did is told twice', 'told.retain { e => e.path.len() <= 3 || e.path[0..2] != label }', 'let _ = told.len()')
    , @('src\app\core.blood', 'app', 'hidden folders are not saved', '\n$extra$hide$folders$lists$own$saved"', '\n$extra$folders$lists$own$saved"')
    , @('src\app\core.blood', 'app', 'a file can be given a name that ends in a dot', 'if last == ''.'' || last == '' '' {', 'if last == '' '' {')
    , @('src\app\core.blood', 'app', 'a file can be given the name of a device', 'if device { return', 'if device && stem.len() == 0 { return')
    , @('src\app\core.blood', 'app', 'files are deleted again after their folder', 'p == up || p.starts_with("$up\\")', 'p == up')
    , @('src\app\shell.blood', 'app', 'renaming replaces files', 'native.wide_path(std.bytes.of_str(to)), 0) != 0', 'native.wide_path(std.bytes.of_str(to)), 1) != 0')
    , @('src\app\start.blood', 'app', 'switched off in Task Manager counts as on', ' || n == 0 || b[0] & 1 == 0', ' || n == 0 || b[0] != 0')
    , @('src\app\start.blood', 'app', 'another copy that starts with Windows counts', 'if std.utf16.utf16_to_utf8_lossy(u) != s.line { return false }', 'let _ = u.len()')
    , @($q, 'engine', 'case: forgets the capitals', 'let b = leaf(mut p, .Case(w))?', 'let b = leaf(mut p, .All)?')
    , @($s, 'engine', 'case: finds names that only start so', 'for i in 0..hay.len() - n + 1 { if hay[i..i + n].eq(needle)', 'for i in 0..1u64 { if hay[i..i + n].eq(needle)')
    , @($q, 'engine', 'a word for a kind of file ignores the text after it', 'let t = leaf(mut p, text_leaf(move w, quoted))?
        return node(mut p, .And { a: k, b: t })?
    }
    if key == "case:"', 'return k
    }
    if key == "case:"')
    , @('src\app\core.blood', 'app', 'saved searches are not saved', '$folders$lists$own$saved"', '$folders$lists$own"')
    , @('src\engine\content.blood', 'engine', 'text is looked for in one case only', 'else if there(hay, at, c.1) { at += c.1.len() }', 'else if there(hay, at, c.0) { at += c.1.len() }')
    , @('src\engine\content.blood', 'engine', 'UTF-16 is passed over', 'wide_le.push((units_le(c.0), units_le(c.1)))', '{}')
    , @('src\engine\content.blood', 'engine', 'every file is a duplicate', 'if keys[a] == keys[b] {', 'if keys[a] <= keys[b] {')
    , @('src\engine\document.blood', 'engine', 'a part may lie past the end of the file', 'if at + p.packed > size { .None }', 'if at > size { .None }')
    , @('src\engine\document.blood', 'engine', 'a damaged part counts as text', '|| std.hash.crc32(xml) != p.crc {', '{')
    , @('src\engine\document.blood', 'engine', 'numbers of shared texts count as text', '&& shared(b, from, end)', '&& false')
    , @('src\native\probe.blood', 'native', 'documents are read as they are packed', 'if plain && engine.is_document(path) {', 'if false {')
    , @('src\native\probe.blood', 'native', 'a letter that only looks alike is taken', 'K32.narrow(page, 0x400,', 'K32.narrow(page, 0,')
    , @('src\app\save.blood', 'app', 'a table gives sizes only for folders', 'let bytes = if dir {', 'let bytes = if !dir {')
    , @($q, 'engine', '! is forgotten for what is put off', 'let not = p.nots % 2 == 1', 'let not = false')
    , @($q, 'engine', 'a group with ! may ask the disk', 'if p.sealed > 0 {', 'if p.sealed > 99 {')
    , @('src\native\probe.blood', 'native', 'text across two blocks is missed', 'let keep = std.num.min(end, n.longest - 1)', 'let keep = std.num.min(end, 0u64)')
    , @('src\native\probe.blood', 'native', 'a file that can''t be read counts as one without the text', 'let .Some(hit) = found else { return false }', 'let hit = found ?? false')
    , @('src\native\probe.blood', 'native', 'created is read as last read', 'within(std.bytes.load_u64_le(info, 4), lo, hi)', '!within(std.bytes.load_u64_le(info, 4), lo, hi)')
    , @($vol, 'native', 'a share is another one after signing in again', 'rest[cut..].clone()', 'rest.clone()')
    , @('src\app\work.blood', 'app', 'duplicates are not looked at again', 'twins_only(db, q.dupe, mut out, stamp)
}', 'true
}')
    , @('src\app\work.blood', 'app', 'the disk is asked after every change', 'if q.late.len() == 0 && a.by is .No {', 'if a.by is .No {')
    , @('src\app\core.blood', 'app', 'filter words in quotes are replaced', 'if fresh && !quoted {', 'if fresh {')
    , @('src\app\core.blood', 'app', 'recent searches pile up', 'if x != q && out.len() < MAX_RECENT', 'if x != q')
    , @($pdf, 'engine', 'a locked PDF is read anyway', '|| is_encrypted(data, doc.objs) ||', '||')
    , @($pdf, 'engine', 'any file is taken for a PDF', '|| !has_header(data) {', '{')
    , @($pdf, 'engine', 'pictures of letters count as text', 'if doc.fonts[at].glyphs { doc.whole = false; return }', 'if doc.fonts[at].glyphs { return }')
    , @($pdf, 'engine', 'drawings may hold each other for ever', 'if depth >= PDF_MAX_FORMS {', 'if depth >= 100_000 {')
    , @('src\native\probe.blood', 'native', 'a PDF is searched as it is packed', 'if plain && engine.is_pdf(path) {', 'if false {')
    , @($efu, 'engine', 'a quote that never ends is no damage', 'if !closed { return .None }', '')
    , @($efu, 'engine', 'dates in a list start in 1970', '(unix.to_u64() + FILETIME_EPOCH_DIFF) * 10_000_000', 'unix.to_u64() * 10_000_000')
    , @($efu, 'engine', 'the 31st of February is a day', 'if day >= end { return 0 }', '')
    , @('src\engine\highlight.blood', 'engine', 'what must not be there is bold', 'if neg || ix.to_u64()', 'if ix.to_u64()')
    , @('src\engine\highlight.blood', 'engine', 'bold parts overlap', 'if spans[i].0 <= merged[last].1 {', 'if false {')
    , @($q, 'engine', 'half of a pair counts as a character', ' || (v >= 0xD800 && v < 0xE000)', '')
    , @($q, 'engine', 'the end of a word is taken for a character', 'if i == at && at > 0 && is_word_byte(s[at - 1]) { return .None }', '')
    , @('src\app\core.blood', 'app', 'a folder can be added twice', ' || s.folders.any({ f => f.lower() == p.lower() }) {', ' {')
    , @($work, 'app', 'folders on indexed drives are indexed again', '&& wanted(v.fs, v.label, skip, include)', '&& false')
    , @($work, 'app', 'a folder ends the scan of another', 'if m.folders.contains(m.busy[1]) && !folders.contains(m.busy[1]) {', 'if true {')
    , @($work, 'app', 'the names in a removed folder stay on disk', 'if !asked.contains(f) { let _left', 'if false { let _left')
    , @($vol, 'app', 'a folder that is away loses its index', 'OPEN_EXISTING, BACKUP, 0)
    if h == INVALID { return false }', 'OPEN_EXISTING, BACKUP, 0)')
    , @($work, 'app', 'a list on C: is taken for the drive', '"$path|$root"', 'root.clone()')
    , @($work, 'app', 'a damaged list empties the results', 'let .Some(parts) = engine.read_efu(raw, split_path(path).0) else { return false }', 'let parts = engine.read_efu(raw, split_path(path).0) ?? []')
    , @('src\app\core.blood', 'app', 'a list may send the program to any server', 'if path.starts_with("\\\\") { return !path', 'if false { return !path')
    , @('src\app\core.blood', 'app', 'a folder beside an added one opens too', 'low.starts_with("$top\\")', 'low.starts_with(top)')
    , @('src\app\core.blood', 'app', 'a way to a device counts as a server', ' && p.byte(2) != ''.'' && p.byte(2) != ''?''', '')
    , @('src\native\win32.blood', 'native', 'names on a server are tidied by Windows', 'if far { for c in b"UNC"', 'if false { for c in b"UNC"')
    , @($work, 'app', 'what went away is looked for all the time', '|| now < drives[i].next {', '{')
    , @($work, 'app', 'what went away is scanned before it is back', 'if native.reachable(drives[i].label) { drives[i].need = true }', 'drives[i].need = true')
    , @($work, 'app', 'the pauses never get longer', '30u64 << std.num.min(tries, 6)', '30u64')
    , @($work, 'app', 'created and accessed are mixed up', 'if a.by is .Created { both.0 }', 'if a.by is .Accessed { both.0 }')
    , @($work, 'app', 'an order from the disk is asked for after every change', ' && a.by is .No {', ' {')
    , @($pdf, 'engine', 'a map of codes that ends early is read past its end', 'if at >= n || data[at] != ''<'' { at += 1; continue }
                let lo = read_hex_string(data, mut at, n)
                at = skip_ws(data, at, n)
                if at < n', 'if data[at] != ''<'' { at += 1; continue }
                let lo = read_hex_string(data, mut at, n)
                at = skip_ws(data, at, n)
                if at < n')
    , @($pdf, 'engine', 'a range of codes that ends early is read past its end', '{ at += 10; break }
                if at >= n || data', '{ at += 10; break }
                if data')
    , @('src\engine\document.blood', 'engine', 'a document may unpack to any size', 'if text > MAX_TEXT || stored', 'if stored')
    , @('src\engine\document.blood', 'engine', 'parts of a document may share their bytes', ' || stored > size { return', ' { return')
    , @('src\native\probe.blood', 'native', 'text is looked for behind links', ' || is_link(attrs, tag) }', ' }')
    , @('src\native\probe.blood', 'native', 'every file in OneDrive counts as a link', ' || is_link(attrs, tag) }', ' || attrs & 0x400 != 0 }')
    , @('src\native\probe.blood', 'native', 'a character of no code page is looked for', 'if n.longest == 0 { return .Some(false) }', '')
    , @('src\app\core.blood', 'app', 'a file list may be in no real folder', 'if !near && !far || !engine', 'if !engine')
    , @('src\app\core.blood', 'app', 'a file list may be on a server itself', 'path.split("\\").len() > 4', 'true')
    , @('src\app\core.blood', 'app', 'a list can ask a server by its drive letter', 'c >= ''a'' && c <= ''z'' && far &', 'false && far &')
    , @($pdf, 'engine', 'text cut at the limit counts as whole', 'if out.len() >= PDF_MAX_TEXT { doc.whole = false }', 'let _ = out.len()')
    , @($pdf, 'engine', 'a PDF saved without end is read as unlocked', 'if seen > 1024 { return true }', 'if seen > 10_000_000 { return true }')
    , @($pdf, 'engine', 'unpacked object streams stay without limit', 'if kept > keep { doc.whole = false; break }', 'let _ = keep')
    , @($pdf, 'engine', 'the parts of a page may be of any size', 'if body.len() + more.len() > limit { doc.whole = false; break }', 'let _ = limit')
    , @($pdf, 'engine', 'a code that is in no map goes unnoticed', " else { doc.whole = false }`n                    step", "`n                    step")
    , @($pdf, 'engine', 'a group past 32 bits is accepted', 'if v > 0xFFFF_FFFF || out.len() + 4 > limit', 'if out.len() + 4 > limit')
    , @($pdf, 'engine', 'a raw stream is free', "used += cur.len()`n        return", "let _ = used`n        return")
    , @($pdf, 'engine', 'what a filter makes is free', 'used += next.len()', 'let _ = next.len()')
    , @($pdf, 'engine', 'the rows of a predictor are free', 'used += fix.len()', 'let _ = fix.len()')
    , @($pdf, 'engine', 'a predictor goes past the budget', 'if fix.len() > room - used { used = room; return .None }', '')
    , @($pdf, 'engine', 'hex digits go past their limit', 'if out.len() >= limit { return false }', 'let _ = limit')
    , @($pdf, 'engine', 'runs of zeros go past their limit', 'if n != 0 || out.len() + 4 > limit', 'if n != 0')
    , @($pdf, 'engine', 'base-85 groups go past their limit', 'if v > 0xFFFF_FFFF || out.len() + 4 > limit', 'if v > 0xFFFF_FFFF')
    , @($pdf, 'engine', 'the last base-85 group goes past the limit', 'if out.len() + n - 1 > limit { return false }', '')
    , @($pdf, 'engine', 'a failed zlib stream is free', 'if headed { used += wasted(data[2..data.len()], std.num.min(PDF_MAX_STREAM, room - used)) }', '')
    , @($pdf, 'engine', 'a failed raw stream is free', 'used += wasted(data, limit)', 'let _ = limit')
    , @($pdf, 'engine', 'a damaged stream is measured only at its start', 'if step >= limit { return limit }', 'return step')
    , @($pdf, 'engine', 'a font map that can''t be read goes unnoticed', 'if mapped && cmap is .None { doc.whole = false }', '')
    , @($pdf, 'engine', 'ToUnicode null counts as a map', 'mapped = !b[ts..te].eq(b"null")', 'mapped = true')
    , @($pdf, 'engine', 'ToUnicode given by name is overlooked', 'mapped = !b[ts..te].eq(b"null")', 'mapped = map_at is .Some(_)')
    , @($pdf, 'engine', 'an empty font map is taken for one', ' && cm.entries > 0', '')
    , @($pdf, 'engine', 'what a font map expands to is free', 'if doc.spend(cm.entries * 64) && ', 'if ')
    , @($pdf, 'engine', 'a long list of parts is free', 'if doc.spend(size) {', 'if size > 0 {')
    , @($pdf, 'engine', 'lists of names are free', 'cost += o.end - o.start }', 'let _ = o.end }')
    , @($pdf, 'engine', 'the dictionary of a drawing is free', 'if !doc.spend((dict_end(doc.raw, o.start, o.end) ?? o.end) - o.start) { return }', '')
    , @($pdf, 'engine', 'a number is searched for through all its object', 'let near = std.num.min(oe, os + 256)', 'let near = oe')
    , @($pdf, 'engine', 'no giving up between the parts of a page', "if stop() { return .None }`n        let .Some(o)", 'let .Some(o)')
    , @($pdf, 'engine', 'no giving up before a drawing', "    if stop() { return }`n", '')
    , @($pdf, 'engine', 'no giving up inside a page', 'if steps % 1024 == 0 && stop() { return }', 'let _ = steps')
    , @($pdf, 'engine', 'a page left half way passes for read', "one that was read.`n    if stop() { return .None }", 'one that was read.')
    , @('src\engine\document.blood', 'engine', 'an encrypted part is read', 'if std.bytes.load_u16_le(dir, i + 8) & 1 != 0 || ', 'if ')
    , @('src\engine\document.blood', 'engine', 'a packed part may be of any size', 'p.packed > MAX_PACKED || p.size > MAX_PART ||', 'p.size > MAX_PART ||')
    , @('src\engine\document.blood', 'engine', 'the list of parts may be of any size', 'if at + len > size - tail.len() + i || len > MAX_DIRECTORY { return .None }', 'if at + len > size - tail.len() + i { return .None }')
    , @('src\engine\document.blood', 'engine', 'META-INF counts as document text', ' || name.starts_with("meta-inf/") { return false }', ' { return false }')
)
$dir = Join-Path $Root 'build\mutants'
# The unchanged code comes first: if its tests fail in a copy, no other result means anything.
$all += , @($ix, 'engine', 'control', 'namespace engine', 'namespace engine')
$all += , @($vol, 'native', 'control', 'namespace native', 'namespace native')
$all += , @('src\app\core.blood', 'app', 'control', 'namespace app', 'namespace app')
$numbers = @($Only -split '[, ]+' | Where-Object { $_ } | ForEach-Object { [int]$_ })
$picked = @(1..$all.Count | Where-Object { -not $Only -or $_ -in $numbers -or $_ -gt $all.Count - 3 })
$results = $picked | ForEach-Object -ThrottleLimit $Jobs -Parallel {
    $n = $_; $m = ($using:all)[$n - 1]; $to = Join-Path $using:dir $n
    if (Test-Path $to) { Remove-Item -Recurse -Force $to }
    New-Item -ItemType Directory -Force $to | Out-Null
    Copy-Item -Recurse "$using:Root\src" $to
    Get-ChildItem $using:Root -File -Filter '*.json' | Copy-Item -Destination $to
    Copy-Item "$using:Root\workspace.blood", "$using:Root\package.lock" $to
    $path = Join-Path $to $m[0]; $text = [IO.File]::ReadAllText($path)
    $state = 'no longer fits'; $why = ''
    if ($text.Contains($m[3])) {
        [IO.File]::WriteAllText($path, $text.Replace($m[3], $m[4]))
        Push-Location $to
        $out = @($null | & blood test $m[1] --all-reaching 2>&1 | ForEach-Object { "$_" })
        $code = $LASTEXITCODE
        Pop-Location
        $why = $out | Where-Object { $_ -match 'assert|trap|fail' -and $_ -notmatch 'failed=0' } | Select-Object -First 1
        # Code that doesn't build says nothing about the tests.
        $state = if ($code -eq 0) { 'MISSED' } elseif ($out -match 'definition\(s\) refused|^\[(load|check|access)\]|refused=[1-9]|refused request') { 'does not build' } else { 'caught' }
        $out | Set-Content "$to\log.txt"
    }
    if ($state -eq 'caught' -and $m[2] -ne 'control') { Remove-Item -Recurse -Force $to }
    [pscustomobject]@{ N = $n; State = $state; Bug = $m[2]; Why = $why }
}
$controls = @($results | Where-Object Bug -eq 'control')
$results = @($results | Where-Object Bug -ne 'control')
foreach ($c in $controls) { if ($c.State -ne 'MISSED') { throw "the tests fail without a bug too: see build\mutants\$($c.N)\log.txt" } }
foreach ($r in $results | Sort-Object N) { '{0,3} {1,-15} {2,-46} {3}' -f $r.N, $r.State, $r.Bug, $r.Why }
$bad = @($results | Where-Object State -ne 'caught')
if (-not $results) { throw "no such bug: $Only" }
"$($results.Count - $bad.Count) of $($results.Count) caught"
if ($bad) { throw "not caught: $(($bad.N | Sort-Object) -join ', ')" }
