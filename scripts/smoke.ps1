<#
.SYNOPSIS
Starts the built programs and checks that they work, in a temporary folder.
.DESCRIPTION
The window indexes this computer's own drives into that folder, which is deleted afterwards. Files
are created and removed only inside it. Times go to reports\app.json; no file name does.
#>
. "$PSScriptRoot\common.ps1"
. "$PSScriptRoot\window.ps1"
$sf = "$Bin\sf.exe"
$help = ($null | & $sf help) -join "`n"
if ($LASTEXITCODE -ne 0 -or $help -notmatch 'sf search') { throw 'sf help failed' }
$tmp = Join-Path ([IO.Path]::GetTempPath()) "swiftfind-smoke-$PID"
New-Item -ItemType Directory $tmp | Out-Null
try {
    [IO.File]::WriteAllBytes("$tmp\bad.sfidx", [byte[]](1..200))
    $out = ($null | & $sf search "$tmp\bad.sfidx" x 2>&1) -join "`n"
    if ($LASTEXITCODE -ne 1 -or $out -notmatch 'bad index file') { throw "a damaged index was not refused: $out" }
    'sf runs and refuses a damaged index'

    $r = [ordered]@{}
    $data = "$tmp\data"; $live = "$tmp\live"; $id = "zq$PID$(Get-Random)"
    New-Item -ItemType Directory $data, $live | Out-Null
    # The first start indexes every drive.
    $app = Start-App "$Bin\SwiftFind.exe" $data
    try {
        $r.first_window_ms = $app.WindowMs
        [void](Wait-Rows $app { $args[0] -gt 0 } 120)
        $r.first_results_ms = $app.Clock.Elapsed.TotalMilliseconds
        $r.stall_while_indexing_ms = Measure-Stall $app 1500
        while (@(Get-ChildItem $data -Filter *.sfidx).Count -lt @(& $sf volumes).Count) {
            if ($app.Clock.Elapsed.TotalSeconds -gt 180) { throw 'indexing did not finish in 3 minutes' }
            Start-Sleep -Milliseconds 100
        }
        Start-Sleep -Milliseconds 500
        $r.indexed_ms = $app.Clock.Elapsed.TotalMilliseconds
        $r.rows = Get-Rows $app
    } finally { Stop-App $app }

    # The second start uses the saved indexes.
    $app = Start-App "$Bin\SwiftFind.exe" $data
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
        Set-Query $app $id
        [void](Wait-Rows $app { $args[0] -eq 0 })
        # F5 scans drives that have no change journal. That must not hold up the others.
        [void][Sf.Ui]::PostMessageW($app.Edit, 0x100, 0x74, 0)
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
        Start-Sleep -Milliseconds 200
        # Typing fast: every change is a new search, and only the last one counts.
        $c = [Diagnostics.Stopwatch]::StartNew()
        foreach ($q in 'e', 'ex', 'ext', 'ext:', 'ext:d', 'ext:dl', 'ext:dll') { Set-Query $app $q }
        $r.typing_7_changes_ms = $c.Elapsed.TotalMilliseconds
        [void](Wait-Rows $app { $args[0] -gt 100 })
        Set-Query $app 'e'
        Start-Sleep 3
        $app.Process.Refresh()
        $cpu = $app.Process.TotalProcessorTime
        Start-Sleep 5
        $app.Process.Refresh()
        $r.idle_cpu_percent_of_one_core = ($app.Process.TotalProcessorTime - $cpu).TotalMilliseconds / 50
        $r.working_set_mb = $app.Process.WorkingSet64 / 1MB
        $r.private_mb = $app.Process.PrivateMemorySize64 / 1MB
    } finally { Stop-App $app }
    foreach ($k in @($r.Keys)) { $r[$k] = [Math]::Round($r[$k], 1); "$k $($r[$k])" }
    New-Item -ItemType Directory -Force $Reports | Out-Null
    $r | ConvertTo-Json | Set-Content (Join-Path $Reports 'app.json')
    foreach ($k in 'create_seen_ms', 'rename_seen_ms', 'delete_seen_ms') { if ($r[$k] -gt 1500) { throw "$k took $($r[$k]) ms" } }
} finally { Remove-Item -Recurse -Force $tmp }
