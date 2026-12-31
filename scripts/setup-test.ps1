<#
.SYNOPSIS
Installs, updates and uninstalls with the real installer, in a temporary folder. Needs build\bin and Inno Setup 7.1.
.DESCRIPTION
The installer is compiled with a name, an identity, a registry key and folders of its own, so an installed Seekling, its Start menu entry and
its data are never used. The only trace outside the temporary folder is the entry in Windows' list of apps, which is the test's own and is removed.
#>
. "$PSScriptRoot\common.ps1"
. "$PSScriptRoot\window.ps1"
$tmp = Join-Path ([IO.Path]::GetFullPath([IO.Path]::GetTempPath())) "seekling-setup-$PID"
$names = 'Seekling.exe', 'sf.exe', 'README.md', 'QUERY.md', 'CHANGELOG.md', 'THIRD-PARTY-NOTICES.md', 'LICENSE.txt'
$id = [guid]::NewGuid().ToString().ToUpper()
$name = "Seekling test $PID"
$listed = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\{$id}_is1"
$run = "Software\$name"
$stage = "$tmp\stage"; $data = "$tmp\user data"; $menu = "$tmp\menu"
$failed = @()

function Assert([bool]$Ok, [string]$What) { if (-not $Ok) { throw $What } }
function Test-There([string]$Path) { Test-Path -LiteralPath $Path }
function New-Dummy([string]$Path) {
    [void][IO.Directory]::CreateDirectory([IO.Path]::GetDirectoryName($Path))
    [IO.File]::WriteAllText($Path, 'x')
}
# Runs a program to its end and returns its exit code. The uninstaller goes on in a copy of itself, for which -Wait waits too.
function Invoke-Quiet([string]$Exe, [string[]]$More) {
    (Start-Process $Exe -ArgumentList (@('/VERYSILENT', '/SUPPRESSMSGBOXES', '/NORESTART') + $More) -Wait -PassThru).ExitCode
}
function Install([string]$To, [string[]]$More = @()) {
    Assert ($To.StartsWith("$tmp\")) "$To is outside the temporary folder"
    $code = Invoke-Quiet "$tmp\setup.exe" (@("/DIR=`"$To`"", "/LOG=`"$tmp\setup.log`"") + $More)
    Assert ($code -eq 0) "the installer ended with $code"
    foreach ($n in $names) {
        Assert ((Test-There "$To\$n") -and (Get-FileHash -LiteralPath "$To\$n").Hash -eq (Get-FileHash "$stage\$n").Hash) "$n is not the one of the release"
    }
}
function Uninstall([string]$From, [string[]]$More = @(), [int]$Code = 0) {
    $got = Invoke-Quiet "$From\unins000.exe" $More
    Assert (($got -eq 0) -eq ($Code -eq 0)) "the uninstaller ended with $got"
}
function Test-Case([string]$What, [scriptblock]$Body) {
    try { & $Body | Out-Null; "ok  $What" } catch {
        $script:failed += $What
        "NOT OK  $What`: $_"
    }
}

New-Item -ItemType Directory $tmp, $stage, $menu | Out-Null
try {
    foreach ($n in $names) { if ($n -like '*.exe') { Copy-Item "$Bin\$n" $stage } else { New-Dummy "$stage\$n" } }
    Copy-Item "$PSScriptRoot\install.ps1", "$PSScriptRoot\uninstall.ps1" $stage
    & "$PSScriptRoot\setup.ps1" -Stage $stage -To "$tmp\setup.exe" -Define @{ Name = $name; Id = $id; Programs = $menu; Desktop = "$tmp\desktop"; Data = $data; RunKey = $run } | Out-Null

    Test-Case 'a new installation, and its end' {
        $to = "$tmp\new app"
        New-Dummy "$data\C-1.sfidx"
        Install $to
        Assert (-not (Test-There "$to\uninstall.ps1")) 'uninstall.ps1 is there'
        $link = "$menu\$name.lnk"
        $target = (New-Object -ComObject WScript.Shell).CreateShortcut($link).TargetPath
        Assert ($target -eq "$to\Seekling.exe") "the Start menu entry leads to $target"
        Assert (-not (Test-There "$tmp\desktop")) 'it put something on the desktop unasked'
        $entry = Get-ItemProperty $listed
        Assert ($entry.DisplayName -eq $name -and $entry.DisplayVersion -eq $Version) "Windows lists $($entry.DisplayName) $($entry.DisplayVersion)"
        Uninstall $to
        Assert (-not (Test-There $to)) 'the program folder stayed'
        Assert (-not (Test-There $link)) 'the Start menu entry stayed'
        Assert (-not (Test-There $listed)) 'the entry in the list of apps stayed'
        Assert (Test-There "$data\C-1.sfidx") 'the index went without a question'
    }
    Test-Case 'over a copy of install.ps1' {
        $to = "$tmp\old"
        & "$stage\install.ps1" -To $to -NoShortcut
        foreach ($n in 'BLOOD-LICENSE.txt', 'UNICODE-LICENSE.txt', 'theirs.txt') { New-Dummy "$to\$n" }
        Set-Content "$to\Seekling.exe", "$to\sf.exe" 'old'
        Install $to
        foreach ($n in 'uninstall.ps1', 'BLOOD-LICENSE.txt', 'UNICODE-LICENSE.txt') { Assert (-not (Test-There "$to\$n")) "$n stayed" }
        # And once more over itself, after somebody ran install.ps1 again.
        & "$stage\install.ps1" -To $to -NoShortcut
        Install $to
        & "$stage\install.ps1" -To $to -NoShortcut
        Uninstall $to
        Assert ((Get-ChildItem $to).Name -eq 'theirs.txt') "left: $((Get-ChildItem $to).Name)"
    }
    Test-Case 'only its own start with Windows and its own data' {
        $to = "$tmp\data app"
        Install $to
        $key = New-Item "HKCU:\$run"
        $mine = "`"$($to.ToUpper())\Seekling.exe`" --hidden"
        Set-ItemProperty $key.PSPath 'Seekling' $mine
        Set-ItemProperty $key.PSPath 'Seekling-7' "`"$to 2\Seekling.exe`" --hidden"
        Set-ItemProperty $key.PSPath 'Other' $mine
        $ours = 'C-1.sfidx', 'settings.ini', 'runs.txt', 'C-1.sfidx.7.tmp', 'settings.ini.7.tmp', 'runs.txt.7.tmp', '.C-1.sfidx.blood-tmp-7', '.settings.ini.blood-tmp-7', '.runs.txt.blood-tmp-7'
        $theirs = 'keep.txt', 'notes.7.tmp', 'settings.ini.bak.tmp', 'C-1.sfidx.bak', 'my settings.ini', 'sub\D-1.sfidx'
        foreach ($n in $ours + $theirs) { New-Dummy "$data\$n" }
        Uninstall $to '/REMOVEDATA'
        Assert ((@((Get-Item $key.PSPath).GetValueNames() | Sort-Object) -join ',') -eq 'Other,Seekling-7') "Run has $((Get-Item $key.PSPath).GetValueNames())"
        foreach ($n in $ours) { Assert (-not (Test-There "$data\$n")) "$n stayed" }
        foreach ($n in $theirs) { Assert (Test-There "$data\$n") "$n is not ours and went" }
        Remove-Item -Recurse -LiteralPath $data
        Install $to
        New-Dummy "$data\C-1.sfidx"
        Uninstall $to '/REMOVEDATA'
        Assert (-not (Test-There $data)) 'the empty data folder stayed'
    }
    Test-Case 'a portable copy' {
        $to = "$tmp\portable"
        New-Dummy "$to\data\C-1.sfidx"; New-Dummy "$data\D-1.sfidx"
        [IO.File]::WriteAllText("$to\portable.txt", '')
        Install $to
        Uninstall $to
        Assert ((Test-There "$to\portable.txt") -and (Test-There "$to\data\C-1.sfidx")) 'the data went without a question'
        Install $to
        Uninstall $to '/REMOVEDATA'
        Assert (-not (Test-There $to)) 'the folder stayed'
        Assert (Test-There "$data\D-1.sfidx") 'the data of another copy went'
    }
    foreach ($hidden in $false, $true) {
        Test-Case "while Seekling runs$(if ($hidden) { ' in the notification area' })" {
            $to = "$tmp\running $hidden"; $own = "$tmp\running data $hidden"
            Install $to
            [void][IO.Directory]::CreateDirectory($own)
            # No drive of this computer is indexed.
            "skip=$((@(& "$Bin\sf.exe" volumes) | ForEach-Object { if ($_ -match '^([A-Z]:)') { $Matches[1] } }) -join ',')" | Set-Content "$own\settings.ini"
            $app = Start-App "$to\Seekling.exe" $own
            try {
                if ($hidden) { [void][Sf.Ui]::SetWindowPos($app.Window, 0, 0, 0, 0, 0, 0x97) }
                $written = (Get-Item "$own\settings.ini").LastWriteTimeUtc
                Uninstall $to -Code 1
                Assert (-not $app.Process.HasExited) 'the uninstaller stopped it'
                foreach ($n in $names) { Assert (Test-There "$to\$n") "the uninstaller took $n from under it" }
                Install $to
                Assert ($app.Process.WaitForExit(10000)) 'it still runs'
                Assert ($app.Process.ExitCode -eq 0) "it was stopped by force, code $($app.Process.ExitCode)"
                Assert ((Get-Item "$own\settings.ini").LastWriteTimeUtc -gt $written) 'it did not save its settings'
            } finally { if (-not $app.Process.HasExited) { $app.Process.Kill() } }
            Uninstall $to
            Assert (-not (Test-There $to)) 'the program folder stayed'
        }
    }
} finally {
    if (Test-Path -LiteralPath "HKCU:\$run") { Remove-Item -LiteralPath "HKCU:\$run" }
    if (Test-Path -LiteralPath $listed) { Remove-Item -Recurse -LiteralPath $listed }
    if ($failed -and (Test-Path "$tmp\setup.log")) { Get-Content "$tmp\setup.log" -Tail 60 }
    Remove-Item -Recurse -Force -LiteralPath $tmp
}
if ($failed) { throw "$($failed.Count) failed: $($failed -join '; ')" }
'The installer installs, updates and uninstalls'
