<#
.SYNOPSIS
Checks what the window does to files, that a drive without a journal stays current, and that there is only ever one copy.
.DESCRIPTION
Everything happens on a temporary folder that gets a drive letter of its own; the real drives are left out. Files are
deleted for good there, never into the recycle bin. Nothing is written to the registry.
#>
param([string]$Picture)
. "$PSScriptRoot\common.ps1"
. "$PSScriptRoot\window.ps1"
Add-Type -Namespace Sf -Name Count -MemberDefinition '[DllImport("user32")] public static extern uint GetGuiResources(IntPtr process, uint what);'
function Assert([bool]$Ok, [string]$What) { if (-not $Ok) { throw "failed: $What" }; "ok  $What" }
function Wait-Until([scriptblock]$Test, [string]$What, [int]$Seconds = 10) {
    $c = [Diagnostics.Stopwatch]::StartNew()
    while (-not (& $Test)) { if ($c.Elapsed.TotalSeconds -gt $Seconds) { throw "failed: $What" }; Start-Sleep -Milliseconds 20 }
    "ok  $What ($([int]$c.Elapsed.TotalMilliseconds) ms)"
}
# Shows the one file with this name and selects it, as the arrow key does.
function Select-File($App, [string]$Name) {
    Set-Query $App "file:`"$Name`""
    # The list may already have one row, from the search before.
    Start-Sleep -Milliseconds 60
    [void](Wait-Rows $App { $args[0] -eq 1 })
    [void][Sf.Ui]::PostMessageW($App.Edit, 0x100, 0x28, 0)
    Start-Sleep -Milliseconds 150
}
# Opens the box for the name with F2, and returns it.
function Open-Name($App) {
    Send-Key $App 0x71
    $e = [Sf.Ui]::SendMessageW($App.List, 0x1018, 0, 0)
    if ($e -eq [IntPtr]::Zero) { throw 'F2 opened no box' }
    $e
}
function Get-Use($App) {
    $App.Process.Refresh()
    [pscustomobject]@{ Gdi = [Sf.Count]::GetGuiResources($App.Process.Handle, 0); User = [Sf.Count]::GetGuiResources($App.Process.Handle, 1); Handles = $App.Process.HandleCount; MB = [Math]::Round($App.Process.PrivateMemorySize64 / 1MB, 1) }
}
$tmp = Join-Path ([IO.Path]::GetTempPath()) "seekling-actions-$PID"
$data = "$tmp\data"; $slow = "$tmp\slow"; $drive = ''
New-Item -ItemType Directory $data, "$slow\hush", "$slow\deep\er" | Out-Null
try {
    $skip = @(& "$Bin\sf.exe" volumes | ForEach-Object { if ($_ -match '^\s*([A-Z]:)') { $Matches[1] } }) -join ','
    foreach ($n in 'one.txt', 'two.txt', 'hush\three.txt', 'deep\er\four.txt') { Set-Content "$slow\$n" 'x' }
    $drive = New-TestDrive $slow
    "skip=$skip`nhide=hush" | Set-Content "$data\settings.ini"
    $app = Start-App "$Bin\Seekling.exe" $data
    try {
        Set-Query $app 'file:'
        [void](Wait-Rows $app { $args[0] -eq 3 } 30)
        Wait-Idle $app
        'ok  a hidden folder is left out'

        Set-Content "$slow\five.txt" 'x'
        Wait-Until { (Get-Rows $app) -eq 4 } 'a new file shows up on a drive without a journal'
        Set-Content "$slow\hush\six.txt" 'x'
        Move-Item "$slow\deep" "$slow\moved"
        Set-Query $app "path:${drive}\moved\er\four"
        Wait-Until { (Get-Rows $app) -eq 1 } 'a moved folder takes its files along'
        Remove-Item -Recurse "$slow\moved"
        Wait-Until { (Get-Rows $app) -eq 0 } 'a deleted folder goes with its files'
        New-Item -ItemType Directory "$tmp\in\a\b" | Out-Null; Set-Content "$tmp\in\a\b\seven.txt" 'x'
        Move-Item "$tmp\in" "$slow\in"
        Set-Query $app 'seven'
        Wait-Until { (Get-Rows $app) -eq 1 } 'a folder that comes from elsewhere is listed with its files'

        Select-File $app 'one.txt'
        $e = Open-Name $app
        $s = [Text.StringBuilder]::new(300); [void][Sf.Ui]::ReadText($e, 0x0D, 300, $s)
        $sel = [long][Sf.Ui]::SendMessageW($e, 0xB0, 0, 0)
        Assert ("$s" -eq 'one.txt' -and ($sel -shr 16) -eq 3 -and ($sel -band 0xFFFF) -eq 0) "F2 edits the name with its first part selected ('$s')"
        [void][Sf.Ui]::SendText($e, 0x0C, 0, 'uno.txt')
        [void][Sf.Ui]::PostMessageW($e, 0x100, 0x1B, 0)
        Start-Sleep -Milliseconds 300
        Assert ((Test-Path "$slow\one.txt") -and -not (Test-Path "$slow\uno.txt")) 'Escape leaves the name'
        $e = Open-Name $app
        [void][Sf.Ui]::SendText($e, 0x0C, 0, 'two.txt')
        [void][Sf.Ui]::PostMessageW($e, 0x100, 0x0D, 0)
        [void][Sf.Ui]::PostMessageW((Wait-Box $app), 0x10, 0, 0)
        Assert ((Test-Path "$slow\one.txt") -and (Test-Path "$slow\two.txt")) 'a name that is taken is refused'
        Start-Sleep -Milliseconds 200
        $e = Open-Name $app
        [void][Sf.Ui]::SendText($e, 0x0C, 0, 'uno é.txt')
        [void][Sf.Ui]::PostMessageW($e, 0x100, 0x0D, 0)
        Wait-Until { (Test-Path "$slow\uno é.txt") -and -not (Test-Path "$slow\one.txt") } 'Enter renames the file'
        Set-Query $app 'uno'
        Wait-Until { (Get-Rows $app) -eq 1 } 'and the list knows'

        Select-File $app 'two.txt'
        Send-Key $app 0x2E 0x10
        [void][Sf.Ui]::PostMessageW((Wait-Box $app), 0x10, 0, 0)
        Start-Sleep -Milliseconds 300
        Assert (Test-Path "$slow\two.txt") 'Shift+Delete asks, and closing the question deletes nothing'
        Send-Key $app 0x2E 0x10
        $box = Wait-Box $app
        # The question is a task dialog (TDM_CLICK_BUTTON with Yes) or an ordinary one.
        [void][Sf.Ui]::PostMessageW($box, 0x466, 6, 0); [void][Sf.Ui]::PostMessageW($box, 0x111, 6, 0)
        Wait-Until { -not (Test-Path "$slow\two.txt") } 'a yes deletes the file for good'
        Wait-Until { (Get-Rows $app) -eq 0 } 'and it leaves the list'

        # Ctrl+H, then "Save this search"; later the saved one comes below "Save this search".
        Set-Query $app 'case:uno'
        Send-Key $app 0x48 0x11
        Select-Entry $app 1
        Set-Query $app 'seven'
        Send-Key $app 0x48 0x11
        Select-Entry $app 2
        Assert ((Get-Query $app) -ceq 'case:uno') 'Ctrl+H saves a search and brings it back'
        Wait-Until { (Get-Rows $app) -eq 1 } 'and it runs'

        # A filter of one's own, contents, dates and duplicates.
        Set-Query $app 'mine:=ext:txt !seven'
        Send-Key $app 0x48 0x11
        Select-Entry $app 1
        Assert ((Get-Query $app) -ceq 'mine: ') 'Ctrl+H makes a filter'
        Set-Content "$slow\words.txt" 'Zebra crossing'; Set-Content "$slow\in\words.txt" 'nothing'
        # Such results don't refresh themselves, so the index has to know the files first.
        Set-Query $app 'words'
        # The list has two rows already, from the search before.
        Start-Sleep -Milliseconds 60
        Wait-Until { (Get-Rows $app) -eq 2 } 'two files of one name are there'
        Set-Query $app 'mine: content:ZEBRA'
        Wait-Until { (Get-Rows $app) -eq 1 } 'a file is found by its contents'
        Set-Query $app 'dupe:words dc:today'
        Wait-Until { (Get-Rows $app) -eq 2 } 'duplicates made today are found'
        Set-Query $app 'dupe:words !content:zebra'
        Wait-Until { (Get-Rows $app) -eq 0 } 'and are none once their twin is ruled out'
        # Saving is only asked for: Windows would remember the file in the registry.
        Set-Query $app 'words'
        Wait-Until { (Get-Rows $app) -eq 2 } 'the list to save is there'
        Send-Key $app 0x53 0x11
        [void][Sf.Ui]::PostMessageW((Wait-Box $app), 0x10, 0, 0)
        Start-Sleep -Milliseconds 500
        Assert ((Get-Rows $app) -eq 2 -and -not (Test-Path "$slow\list.csv") -and -not (Test-Path "$data\list.csv")) 'Ctrl+S asks where, and closing the question saves nothing'
        Remove-Item "$slow\words.txt", "$slow\in\words.txt"

        # What repeats a lot must not add up. The first rounds fill caches.
        Set-Content "$slow\again.txt" 'x'
        $use = foreach ($round in 0..2) {
            foreach ($i in 1..40) {
                Set-Content "$slow\n$i.txt" 'x'
                Set-Query $app "file:$(if ($i % 2) { 'again' } else { 'n' })"
                if ($i % 4 -eq 0) {
                    Select-File $app 'again.txt'
                    $e = Open-Name $app
                    [void][Sf.Ui]::PostMessageW($e, 0x100, 0x1B, 0)
                }
                Remove-Item "$slow\n$i.txt"
            }
            # Contents are read to the end here, and given up halfway by the next search.
            foreach ($i in 1..10) {
                Set-Query $app "file: content:nothing$i"; Start-Sleep -Milliseconds $(if ($i % 2) { 450 } else { 310 })
            }
            Set-Query $app 'again'
            Start-Sleep -Seconds 2
            Get-Use $app
        }
        $use | ForEach-Object { "    $_" }
        Assert ($use[2].Gdi -le $use[1].Gdi + 3 -and $use[2].User -le $use[1].User + 3 -and $use[2].Handles -le $use[1].Handles + 10 -and $use[2].MB -le $use[1].MB + 4) 'handles and memory do not grow'
        $cpu = $app.Process.TotalProcessorTime.TotalMilliseconds; Start-Sleep -Seconds 5; $app.Process.Refresh()
        $cpu = $app.Process.TotalProcessorTime.TotalMilliseconds - $cpu
        Assert ($cpu -le 150) "at rest it does nothing ($cpu ms of processor time in 5 s)"

        # The window is closed while a drag, which has a message loop of its own, is under way.
        Select-File $app 'again.txt'
        [Sf.Ui]::Hold($app.Window, 1, $true)
        [void][Sf.Ui]::PostMessageW($app.Window, 0x8008, 0, 0)
        Start-Sleep -Milliseconds 400
        [void][Sf.Ui]::PostMessageW($app.Window, 0x10, 0, 0)
        Start-Sleep -Milliseconds 200
        [Sf.Ui]::Hold($app.Window, 1, $false)
        foreach ($m in 0x202, 0x100) { [void][Sf.Ui]::PostMessageW($app.List, $m, 0x1B, 0) }
        if (-not $app.Process.WaitForExit(8000)) { $app.Process.Kill(); $app.Process.WaitForExit(); throw 'failed: closed during a drag, it kept running without a window' }
        'ok  closing it during a drag ends it'
        $app = Start-App "$Bin\Seekling.exe" $data

        # Many starts at once, half of them as Windows starts it at sign-in.
        $more = foreach ($i in 1..15) { Start-Process "$Bin\Seekling.exe" -ArgumentList (@('--data', "`"$data`"") + @(if ($i % 2) { '--hidden' })) -PassThru }
        foreach ($p in $more) { if (-not $p.WaitForExit(20000)) { $p.Kill(); throw 'failed: another copy kept running' } }
        $app.Process.Refresh()
        Assert (-not $app.Process.HasExited -and @($more | Where-Object ExitCode -NE 0).Count -eq 0) '15 more starts leave one copy'
    } finally { Stop-App $app }
    Start-Sleep -Milliseconds 500
    Assert (@(Get-Process Seekling -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq "$Bin\Seekling.exe" }).Count -eq 0) 'nothing starts it again after it is closed'

    # What was seen while it ran is in the saved index. Without the tray icon a hidden start waits as a minimized window.
    $app = Start-Process "$Bin\Seekling.exe" -ArgumentList '--data', "`"$data`"", '--hidden' -PassThru
    $app = [pscustomobject]@{ Process = $app; Window = [IntPtr]::Zero; Edit = 0; List = 0 }
    try {
        $c = [Diagnostics.Stopwatch]::StartNew()
        while ($app.Window -eq [IntPtr]::Zero) { if ($c.Elapsed.TotalSeconds -gt 10) { throw 'no window' }; Start-Sleep -Milliseconds 20; $app.Window = [Sf.Ui]::Find($app.Process.Id) }
        $app.Edit = [Sf.Ui]::GetDlgItem($app.Window, 1); $app.List = [Sf.Ui]::GetDlgItem($app.Window, 2)
        Assert ([Sf.Ui]::GetWindowLongW($app.Window, -16) -band 0x20000000) 'a hidden start without the icon is minimized'
        Set-Query $app 'uno | seven'
        Wait-Until { (Get-Rows $app) -eq 2 } 'the next start has the changes without a scan'
        Assert ((Get-Content "$data\settings.ini") -ccontains 'saved=case:uno' -and (Get-Content "$data\settings.ini") -ccontains 'filter=mine:=ext:txt !seven') 'the saved search and the filter are still there'
    } finally { Stop-App $app }

    # A folder and a file list, with every drive left out, and the columns whose dates only the disk has.
    $data = "$tmp\data2"; $shelf = "$tmp\shelf"; $list = "$tmp\old.efu"
    New-Item -ItemType Directory $data, "$shelf\in" | Out-Null
    foreach ($n in 'report one.txt', 'in\Report two.txt') { Set-Content "$shelf\$n" 'x' }
    "Filename,Size,Date Modified,Date Created,Attributes`r`n`"Z:\Gone\report three.txt`",5,,,32`r`n" | Set-Content -NoNewline $list
    $skip = @(& "$Bin\sf.exe" volumes | ForEach-Object { if ($_ -match '^\s*([A-Z]:)') { $Matches[1] } }) -join ','
    "skip=$skip`nfolder=$shelf`nfilelist=$list`nshow_created=1`nshow_accessed=1" | Set-Content "$data\settings.ini"
    $app = Start-App "$Bin\Seekling.exe" $data
    try {
        Set-Query $app 'file:report'
        Wait-Until { (Get-Rows $app) -eq 3 } 'a folder and a file list are searched together'
        Set-Query $app 'filelistfilename:old'
        Wait-Until { (Get-Rows $app) -eq 3 } 'a list can be asked for alone'
        Set-Query $app 'file:report'
        Set-Content "$shelf\in\report four.txt" 'x'
        Wait-Until { (Get-Rows $app) -eq 4 } 'a new file in the folder shows up'
        "Filename`r`nZ:\report five.txt`r`nZ:\report six.txt`r`n" | Set-Content -NoNewline $list
        Wait-Until { (Get-Rows $app) -eq 5 } 'a list that changed is read again' 20
        Start-Sleep -Milliseconds 500
        if ($Picture) { Save-Picture $app $Picture }
        $use = foreach ($round in 0..2) {
            foreach ($i in 1..60) { Set-Query $app $(if ($i % 2) { 'repo' } else { "file:report $('t' * ($i % 3))" }); Start-Sleep -Milliseconds 40; [void][Sf.Ui]::UpdateWindow($app.List) }
            foreach ($i in 1..3) { [IO.File]::WriteAllText($list, "Filename`r`nZ:\report $i.txt`r`nZ:\report six.txt`r`n$('x' * $i)"); Set-Content "$shelf\m$i.txt" 'x'; Start-Sleep -Milliseconds 700; Remove-Item "$shelf\m$i.txt" }
            Start-Sleep -Seconds 5
            Get-Use $app
        }
        $use | ForEach-Object { "    $_" }
        Assert ($use[2].Gdi -le $use[1].Gdi + 3 -and $use[2].Handles -le $use[1].Handles + 10 -and $use[2].MB -le $use[1].MB + 4) 'bold names, dates and lists leave nothing behind'
    } finally { Stop-App $app }

    # The same folder as if it were on a server, where this account may use the share that Windows makes of a drive.
    $far = '\\localhost\' + $shelf[0] + '$' + $shelf.Substring(2)
    if (Test-Path $far) {
        "skip=$skip`nfolder=$far`nfilelist=$list`nshow_created=1" | Set-Content "$data\settings.ini"
        [IO.File]::WriteAllText($list, "Filename`r`n\\localhost\nowhere\report nine.txt`r`n")
        $app = Start-App "$Bin\Seekling.exe" $data
        try {
            Set-Query $app 'file:report'
            Wait-Until { (Get-Rows $app) -eq 4 } 'a folder on a server is searched' 60
            Set-Content "$shelf\in\report ten.txt" 'x'
            Wait-Until { (Get-Rows $app) -eq 5 } 'and followed'
            Set-Query $app 'file:report content:x'
            Wait-Until { (Get-Rows $app) -eq 4 } 'its files are read'
            Select-File $app 'report ten.txt'
            $e = Open-Name $app
            [void][Sf.Ui]::SendText($e, 0x0C, 0, 'elf.txt')
            [void][Sf.Ui]::PostMessageW($e, 0x100, 0x0D, 0)
            Wait-Until { Test-Path "$shelf\in\elf.txt" } 'and can be renamed'
        } finally { Stop-App $app }
    } else { '--  a folder on a server: not tried, this account may not use the share' }

    # What is opened is counted, on the disk soon after, and first when sorted by that.
    $data = "$tmp\data3"; $shelf = "$tmp\used"
    New-Item -ItemType Directory $data, $shelf | Out-Null
    Set-Content "$shelf\go.cmd" '@echo x>>"%~dp0ran.log"'; Set-Content "$shelf\aa.cmd" '@rem'
    "skip=$skip`nfolder=$shelf`nshow_runs=1`nsort=7`ndesc=1" | Set-Content "$data\settings.ini"
    $app = Start-App "$Bin\Seekling.exe" $data
    try {
        Set-Query $app 'ext:cmd'
        Wait-Until { (Get-Rows $app) -eq 2 } 'nothing was opened yet'
        foreach ($i in 1..2) {
            Select-File $app 'go.cmd'
            Send-Key $app 0x0D
            Wait-Until { (Test-Path "$data\runs.txt") -and (Get-Content -Raw "$data\runs.txt") -ceq "$i`t$shelf\go.cmd`n" } "opening a file is counted ($i)"
        }
        Wait-Until { (Test-Path "$shelf\ran.log") } 'and it did open'
        Set-Query $app 'runcount:2'
        Wait-Until { (Get-Rows $app) -eq 1 } 'it is found by its count'
        Select-File $app 'go.cmd'
        $e = Open-Name $app
        [void][Sf.Ui]::SendText($e, 0x0C, 0, 'zz.cmd')
        [void][Sf.Ui]::PostMessageW($e, 0x100, 0x0D, 0)
        Wait-Until { (Get-Content -Raw "$data\runs.txt") -ceq "2`t$shelf\zz.cmd`n" } 'the count follows a renamed file'
        # Without a selection Enter in the search box opens the first result: by name that would be aa.cmd.
        Set-Query $app 'ext:cmd'
        Wait-Until { (Get-Rows $app) -eq 2 } 'both are listed'
        [void][Sf.Ui]::PostMessageW($app.Edit, 0x100, 0x0D, 0)
        Wait-Until { (Get-Content -Raw "$data\runs.txt") -ceq "3`t$shelf\zz.cmd`n" } 'the most opened is first'
    } finally { Stop-App $app }
    "count_runs=0`n$(Get-Content -Raw "$data\settings.ini")" -replace '(?m)^(count_runs|show_runs)=1\r?\n', '' | Set-Content "$data\settings.ini"
    $app = Start-App "$Bin\Seekling.exe" $data
    try {
        Set-Query $app 'runcount:3'
        Wait-Until { (Get-Rows $app) -eq 1 } 'the next start knows the counts'
        $was = (Get-Item "$shelf\ran.log").Length
        [void][Sf.Ui]::PostMessageW($app.Edit, 0x100, 0x0D, 0)
        Wait-Until { (Get-Item "$shelf\ran.log").Length -gt $was } 'a file is opened with counting off'
        # The gear menu, View, Times Opened.
        [void][Sf.Ui]::PostMessageW([Sf.Ui]::GetDlgItem($app.Window, 3), 0xF5, 0, 0)
        $c = [Diagnostics.Stopwatch]::StartNew()
        while (($menu = [Sf.Ui]::Menu($app.Process.Id)) -eq [IntPtr]::Zero) { if ($c.Elapsed.TotalSeconds -gt 5) { throw 'no menu' }; Start-Sleep -Milliseconds 20 }
        Start-Sleep -Milliseconds 100
        foreach ($k in 0x28, 0x28, 0x27, 0x28, 0x28, 0x28, 0x0D) { [void][Sf.Ui]::PostMessageW($menu, 0x100, $k, 0); Start-Sleep -Milliseconds 60 }
        $wide = { $n = 0; foreach ($i in 0..7) { $n += [long][Sf.Ui]::SendMessageW($app.List, 0x101D, $i, 0) }; $n }
        Wait-Until { [long][Sf.Ui]::SendMessageW($app.List, 0x101D, 7, 0) -gt 0 } 'the column is switched on in the menu'
        $r = [Sf.Ui]::SendMessageW($app.List, 0x101D, 1, 0)
        Assert ((& $wide) -le 1080 * [Sf.Ui]::SendMessageW($app.List, 0x101D, 7, 0) / 70 -and [long]$r -ge 160) "and fits into the window (paths are $r wide)"
        Start-Sleep -Milliseconds 300
        if ($Picture) { Save-Picture $app ($Picture -replace '(\.\w+)$', '-runs$1') }
    } finally { Stop-App $app }
    Assert ((Get-Content -Raw "$data\runs.txt") -ceq "3`t$shelf\zz.cmd`n") 'and is not counted'
} finally {
    if ($drive) { Remove-TestDrive $drive }
    Remove-Item -Recurse -Force $tmp
}
