<#
.SYNOPSIS
Starts the built programs and checks that they work, in a temporary folder.
.DESCRIPTION
The window indexes this computer's own drives into that folder, which is deleted afterwards. Files
are created and removed only inside it. Times go to reports\app.json; no file name does.

Real drives without a change journal are left out, because every full pass over a WinBtrfs drive costs
kernel memory until the next restart (see ARCHITECTURE.md). So are foreign drives, with a file system other than
NTFS, ReFS, FAT, FAT32 or exFAT, which the app leaves off unless told otherwise. A temporary folder with a drive
letter of its own stands in for drives without a journal, and shows that they are scanned on F5 and at no other time
after the first start.
.PARAMETER AllDrives
Indexes the real drives without a journal too, at the first start and on each F5. Foreign ones are switched on in
settings.ini: the first start leaves them out, and each of three F5s scans them after a yes to the app's question.
#>
param([switch]$AllDrives)
. "$PSScriptRoot\common.ps1"
. "$PSScriptRoot\window.ps1"
$sf = "$Bin\sf.exe"
$help = ($null | & $sf help) -join "`n"
if ($LASTEXITCODE -ne 0 -or $help -notmatch 'sf search') { throw 'sf help failed' }
$tmp = Join-Path ([IO.Path]::GetTempPath()) "seekling-smoke-$PID"
$drive = ''
New-Item -ItemType Directory $tmp | Out-Null
try {
    [IO.File]::WriteAllBytes("$tmp\bad.sfidx", [byte[]](1..200))
    $out = ($null | & $sf search "$tmp\bad.sfidx" x 2>&1) -join "`n"
    if ($LASTEXITCODE -ne 1 -or $out -notmatch 'bad index file') { throw "a damaged index was not refused: $out" }
    'sf runs and refuses a damaged index'

    $r = [ordered]@{}
    $data = "$tmp\data"; $live = "$tmp\live"; $id = "zq$PID$(Get-Random)"; $far = "zp$PID$(Get-Random)"
    New-Item -ItemType Directory $data, $live, "$tmp\slow" | Out-Null
    # What sf says about the drives, before the test drive is added.
    $volumes = @(& $sf volumes)
    # Only these file systems are indexed unless settings.ini names a drive in include=. All others are foreign.
    $foreign = @($volumes | ForEach-Object { if ($_ -match '^([A-Z]:) (.*) serial=' -and $Matches[2] -notin 'NTFS', 'ReFS', 'FAT', 'FAT32', 'exFAT') { $Matches[1] } })
    # Without -AllDrives the foreign drives are off anyway. They are skipped too, so that a bug in the app can't scan one.
    $skip = @(if (-not $AllDrives) { @($volumes | ForEach-Object { if ($_ -match '^([A-Z]:).* no journal$') { $Matches[1] } }) + $foreign | Select-Object -Unique })
    # With -AllDrives they are switched on. The first start still leaves them out, and F5 brings them in after a yes.
    $wanted = @(if ($AllDrives) { $foreign })
    $answer = if ($wanted) { 'yes' } else { '' }
    @("skip=$($skip -join ',')") + @(if ($wanted) { "include=$($wanted -join ',')" }) | Set-Content "$data\settings.ini"
    "drives left out: $(if ($skip) { $skip -join ', ' } else { 'none' })"
    $drive = New-TestDrive "$tmp\slow"
    if (-not (@(& $sf volumes) -match "^$drive.* no journal$")) { throw "$drive should be a drive without a journal" }
    Set-Content "$tmp\slow\$far-one.txt" 'x'
    # The first start indexes every drive that is neither left out nor foreign.
    $app = Start-App "$Bin\Seekling.exe" $data
    try {
        $r.first_window_ms = $app.WindowMs
        [void](Wait-Rows $app { $args[0] -gt 0 } 120)
        $r.first_results_ms = $app.Clock.Elapsed.TotalMilliseconds
        $r.stall_while_indexing_ms = Measure-Stall $app 1500
        while (@(Get-ChildItem $data -Filter *.sfidx).Count -lt @(& $sf volumes).Count - $skip.Count - $wanted.Count) {
            if ($app.Clock.Elapsed.TotalSeconds -gt 180) { throw 'indexing did not finish in 3 minutes' }
            Start-Sleep -Milliseconds 100
        }
        Start-Sleep -Milliseconds 500
        $r.indexed_ms = $app.Clock.Elapsed.TotalMilliseconds
        foreach ($d in $foreign) { if (Test-Path "$data\$($d[0])-*.sfidx") { throw "$d was scanned at the first start" } }
        if ($wanted) {
            Send-F5 $app $answer
            $c = [Diagnostics.Stopwatch]::StartNew()
            while ($wanted | Where-Object { -not (Test-Path "$data\$($_[0])-*.sfidx") }) {
                if ($c.Elapsed.TotalSeconds -gt 180) { throw "F5 did not index $($wanted -join ', ') in 3 minutes" }
                Start-Sleep -Milliseconds 100
            }
            Wait-Idle $app
            Start-Sleep -Milliseconds 500
        }
        # The goals for the second start go by this, so what F5 brought in has to be counted.
        $r.rows = Get-Rows $app
    } finally { Stop-App $app }

    # The second start uses the saved indexes, however old they are.
    Set-Content "$tmp\slow\$far-two.txt" 'x'
    $saved = Get-Item "$data\$($drive[0])-*.sfidx"
    $old = (Get-Date).AddDays(-1)
    $saved.LastWriteTime = $old
    $app = Start-App "$Bin\Seekling.exe" $data
    try {
        $r.window_ms = $app.WindowMs
        [void](Wait-Rows $app { $args[0] -gt 0 })
        $r.results_ms = $app.Clock.Elapsed.TotalMilliseconds
        Start-Sleep 2
        # Scrolling through 200 pages, drawing each one.
        $c = [Diagnostics.Stopwatch]::StartNew()
        foreach ($i in 1..200) {
            [void][Sf.Ui]::SendMessageW($app.List, 0x115, 3, 0)
            [void][Sf.Ui]::UpdateWindow($app.List)
        }
        $r.scroll_page_ms = $c.Elapsed.TotalMilliseconds / 200
        # The folder is also on a drive with a journal, hence the path. The thread of the slow drives looks
        # around every 5 seconds, and by now it must have done so without a scan.
        Set-Query $app "path:$drive $far"
        [void](Wait-Rows $app { $args[0] -eq 1 })
        while ($app.Clock.Elapsed.TotalSeconds -lt 12) { Start-Sleep -Milliseconds 100 }
        $saved.Refresh()
        if ((Get-Rows $app) -ne 1 -or $saved.LastWriteTime -ne $old) { throw "$drive was scanned without F5" }
        Send-F5 $app $answer
        [void](Wait-Rows $app { $args[0] -eq 2 } 120)
        "$drive, without a journal, was scanned on F5 only"
        Set-Query $app $id
        [void](Wait-Rows $app { $args[0] -eq 0 })
        # F5 scans drives that have no change journal. That must not hold up the others.
        Send-F5 $app $answer
        Start-Sleep -Milliseconds 300
        Set-Content "$live\$id-one.txt" 'x'
        $r.create_seen_ms = Wait-Rows $app { $args[0] -eq 1 }
        Set-Query $app "$id-two"
        [void](Wait-Rows $app { $args[0] -eq 0 })
        Rename-Item "$live\$id-one.txt" "$id-two.txt"
        $r.rename_seen_ms = Wait-Rows $app { $args[0] -eq 1 }
        Remove-Item "$live\$id-two.txt"
        $r.delete_seen_ms = Wait-Rows $app { $args[0] -eq 0 }
        Set-Query $app 'regex:('
        # The list is empty already, from the search before.
        Start-Sleep -Milliseconds 60
        [void](Wait-Rows $app { $args[0] -eq 0 })
        if ((Get-Status $app 4) -ne 'the regular expression is not valid') { throw "a bad pattern shows: $(Get-Status $app 4)" }
        # Every filter has to work with every kind of query.
        Set-Query $app 'regex:^[a-z]'
        [void](Wait-Rows $app { $args[0] -gt 0 })
        foreach ($i in 1, 2, 7) { Set-Filter $app $i; Start-Sleep -Milliseconds 150; [void](Wait-Rows $app { $args[0] -gt 0 }) }
        if ((Get-Status $app 4) -notmatch ' results ') { throw "a filter with a pattern shows: $(Get-Status $app 4)" }
        Set-Filter $app 0
        # The rescan has to be over, or it would count as idle work.
        Wait-Idle $app
        # Typing fast: every change is a new search, and only the last one counts.
        $c = [Diagnostics.Stopwatch]::StartNew()
        foreach ($q in 'e', 'ex', 'ext', 'ext:', 'ext:d', 'ext:dl', 'ext:dll') { Set-Query $app $q }
        $r.typing_7_changes_ms = $c.Elapsed.TotalMilliseconds
        [void](Wait-Rows $app { $args[0] -gt 100 })
        # At rest, and with millions of results on screen that any program's files can change.
        foreach ($k in @('idle_cpu_percent_of_one_core', $id), @('huge_list_cpu_percent_of_one_core', 'e')) {
            Set-Query $app $k[1]
            Start-Sleep 3
            $app.Process.Refresh()
            $cpu = $app.Process.TotalProcessorTime
            Start-Sleep 5
            $app.Process.Refresh()
            $r[$k[0]] = ($app.Process.TotalProcessorTime - $cpu).TotalMilliseconds / 50
        }
        $r.working_set_mb = $app.Process.WorkingSet64 / 1MB
        $r.private_mb = $app.Process.PrivateMemorySize64 / 1MB
    } finally { Stop-App $app }
    # Neither a start nor F5 may touch a drive that is off.
    if (-not $AllDrives) { foreach ($d in $foreign) { if (Test-Path "$data\$($d[0])-*.sfidx") { throw "$d was scanned although it is off" } } }
    foreach ($k in @($r.Keys)) { $r[$k] = [Math]::Round($r[$k], 1); "$k $($r[$k])" }
    New-Item -ItemType Directory -Force $Reports | Out-Null
    $r | ConvertTo-Json | Set-Content (Join-Path $Reports 'app.json')
    # The goals. Memory and starting depend on how many files there are.
    $million = $r.rows / 1e6
    $most = @{ create_seen_ms = 1000; rename_seen_ms = 1000; delete_seen_ms = 1000; window_ms = 200; results_ms = 60 * $million + 200; stall_while_indexing_ms = 100; scroll_page_ms = 16; idle_cpu_percent_of_one_core = 2; huge_list_cpu_percent_of_one_core = 15; private_mb = 85 * $million + 20 }
    $bad = @($most.Keys | Where-Object { $r[$_] -gt $most[$_] } | ForEach-Object { "$_ is $($r[$_]), over $([Math]::Round($most[$_], 1))" })
    if ($bad) { throw ($bad -join '; ') }
} finally {
    if ($drive) { Remove-TestDrive $drive }
    Remove-Item -Recurse -Force $tmp
}
