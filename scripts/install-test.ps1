<#
.SYNOPSIS
Checks install.ps1 and uninstall.ps1 with stand-in files in a temporary folder, under the PowerShell that runs this.
.DESCRIPTION
Nothing is installed: LOCALAPPDATA and APPDATA point into that folder while it runs, so the real data folder and
Start menu are never used.
#>
$ErrorActionPreference = 'Stop'
$tmp = [IO.Path]::Combine([IO.Path]::GetFullPath([IO.Path]::GetTempPath()), "seekling-install-$PID")
$names = 'Seekling.exe', 'sf.exe', 'README.md', 'QUERY.md', 'CHANGELOG.md', 'THIRD-PARTY-NOTICES.md', 'LICENSE.txt', 'uninstall.ps1'
# Brackets, spaces and letters outside ASCII, which a script without a BOM can't spell out for 5.1.
$odd = "odd [1] $([char]0xE9)$([char]0x416)"
$release = "$tmp\release [x64]"
$shell = (Get-Process -Id $PID).Path
$drive = ''
$failed = @()

function Assert([bool]$Ok, [string]$What) { if (-not $Ok) { throw $What } }
function Test-There([string]$Path) { Test-Path -LiteralPath $Path }
function New-Dummy([string]$Path) {
    [void][IO.Directory]::CreateDirectory([IO.Path]::GetDirectoryName($Path))
    [IO.File]::WriteAllText($Path, 'x')
}
# The scripts get only paths inside the temporary folder, or on the drive letter that stands for a part of it.
function Assert-Inside([string[]]$Paths) {
    foreach ($p in $Paths) {
        $full = [IO.Path]::GetFullPath($ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($p))
        $inside = $full.StartsWith("$tmp\", 'OrdinalIgnoreCase') -or ($drive -and $full.StartsWith("$drive\", 'OrdinalIgnoreCase'))
        Assert $inside "$p is outside the temporary folder"
    }
}
function Invoke-Install([hashtable]$With) {
    Assert-Inside $env:APPDATA, $env:LOCALAPPDATA
    if ($With.To) { Assert-Inside $With.To }
    & "$release\install.ps1" @With
}
# Without -Data the data folder is "data" beside a portable copy, or under the stand-in LOCALAPPDATA.
function Invoke-Uninstall([hashtable]$With, [string]$Script = "$release\uninstall.ps1") {
    Assert-Inside $env:APPDATA, $env:LOCALAPPDATA, $With.From
    if ($With.Data) { Assert-Inside $With.Data }
    & $Script @With
}
function Test-Case([string]$What, [scriptblock]$Body) {
    Set-Location -LiteralPath $tmp
    try { & $Body | Out-Null; "ok  $What" } catch {
        $script:failed += $What
        "NOT OK  $What`: $_"
    }
}
function Test-Installed([string]$At) { foreach ($n in $names) { Assert (Test-There ([IO.Path]::Combine($At, $n))) "$n is not in $At" } }

$was = @{ Local = $env:LOCALAPPDATA; Roaming = $env:APPDATA; At = (Get-Location).Path }
try {
    $env:LOCALAPPDATA = "$tmp\local"; $env:APPDATA = "$tmp\roaming"
    $programs = "$env:APPDATA\Microsoft\Windows\Start Menu\Programs"
    [void][IO.Directory]::CreateDirectory($programs)
    [void][IO.Directory]::CreateDirectory($release)
    foreach ($n in $names) { New-Dummy "$release\$n" }
    foreach ($s in 'install.ps1', 'uninstall.ps1') { [IO.File]::Copy("$PSScriptRoot\$s", "$release\$s", $true) }
    "PowerShell $($PSVersionTable.PSVersion)"

    Test-Case 'a relative path to a folder that is not there yet' {
        [void][IO.Directory]::CreateDirectory("$tmp\work [2]")
        Set-Location -LiteralPath "$tmp\work [2]"
        $said = Invoke-Install @{ To = "..\$odd\new [3]\..\app"; NoShortcut = $true }
        Assert ($said -eq "Seekling is in $tmp\$odd\app") "it says: $said"
        Test-Installed "$tmp\$odd\app"
        New-Dummy "$tmp\$odd\data\C-1.sfidx"
        Set-Location -LiteralPath "$tmp\$odd"
        Invoke-Uninstall @{ From = '.\app\'; Data = 'data' }
        Assert (-not (Test-There "$tmp\$odd\app")) 'the program folder stayed'
        Assert (-not (Test-There "$tmp\$odd\data")) 'the data folder stayed'
    }
    Test-Case 'brackets in a name touch no other folder' {
        Invoke-Install @{ To = "$tmp\b\app[1]"; NoShortcut = $true }
        Test-Installed "$tmp\b\app[1]"
        # What app[1] and data[1] match when read as patterns.
        foreach ($n in $names) { New-Dummy "$tmp\b\app1\$n" }
        New-Dummy "$tmp\b\data1\C-1.sfidx"
        $ours = 'C-1.sfidx', 'settings.ini', '.C-1.sfidx.blood-tmp-7', '.settings.ini.blood-tmp-7', 'runs.txt', '.runs.txt.blood-tmp-7', 'C-1.sfidx.7.tmp', 'settings.ini.7.tmp', 'runs.txt.7.tmp'
        $theirs = 'keep.txt', 'notes.7.tmp', 'settings.ini.bak.tmp'
        foreach ($n in $ours + $theirs) { New-Dummy "$tmp\b\data[1]\$n" }
        Invoke-Uninstall @{ From = "$tmp\b\app[1]"; Data = "$tmp\b\data[1]" }
        Test-Installed "$tmp\b\app1"
        Assert (Test-There "$tmp\b\data1\C-1.sfidx") 'the neighbour of the data folder lost its index'
        foreach ($n in $ours) { Assert (-not (Test-There "$tmp\b\data[1]\$n")) "$n stayed" }
        foreach ($n in $theirs) { Assert (Test-There "$tmp\b\data[1]\$n") "$n is not ours and went" }
        Assert (-not (Test-There "$tmp\b\app[1]")) 'the program folder stayed'
    }
    Test-Case 'the usual folders, and -KeepData' {
        $to = "$env:LOCALAPPDATA\Programs\Seekling"
        Invoke-Install @{ NoShortcut = $true }
        Test-Installed $to
        New-Dummy "$env:LOCALAPPDATA\Seekling\C-1.sfidx"
        Invoke-Uninstall @{ From = $to; KeepData = $true }
        Assert (Test-There "$env:LOCALAPPDATA\Seekling\C-1.sfidx") '-KeepData did not keep the index'
        Invoke-Install @{ NoShortcut = $true }
        Invoke-Uninstall @{ From = $to }
        Assert (-not (Test-There "$env:LOCALAPPDATA\Seekling")) 'the data folder stayed'
        Assert (-not (Test-There $to)) 'the program folder stayed'
    }
    Test-Case 'an update takes away what 0.2.1 had more' {
        $to = "$tmp\update"
        Invoke-Install @{ To = $to; NoShortcut = $true }
        foreach ($n in 'BLOOD-LICENSE.txt', 'UNICODE-LICENSE.txt') { New-Dummy "$to\$n" }
        Invoke-Install @{ To = $to; NoShortcut = $true }
        Test-Installed $to
        foreach ($n in 'BLOOD-LICENSE.txt', 'UNICODE-LICENSE.txt') { Assert (-not (Test-There "$to\$n")) "$n stayed" }
        foreach ($n in 'BLOOD-LICENSE.txt', 'UNICODE-LICENSE.txt') { New-Dummy "$to\$n" }
        Invoke-Uninstall @{ From = $to; Data = "$tmp\no-data" }
        Assert (-not (Test-There $to)) 'the program folder stayed'
    }
    Test-Case 'a portable copy' {
        $to = "$tmp\portable [4]"
        Invoke-Install @{ To = $to; NoShortcut = $true }
        New-Dummy "$to\data\C-1.sfidx"
        [IO.File]::WriteAllText("$to\portable.txt", '')
        [IO.File]::SetAttributes("$to\portable.txt", 'Hidden')
        Invoke-Uninstall @{ From = $to; KeepData = $true }
        Assert (Test-There "$to\portable.txt") '-KeepData removed portable.txt'
        Assert (Test-There "$to\data\C-1.sfidx") '-KeepData did not keep the index'
        Invoke-Install @{ To = $to; NoShortcut = $true }
        Invoke-Uninstall @{ From = $to }
        Assert (-not (Test-There $to)) 'the folder stayed'
        Invoke-Install @{ To = $to; NoShortcut = $true }
        New-Dummy "$to\portable.txt"
        Invoke-Uninstall @{ From = $to }
        Assert (Test-There "$to\portable.txt") 'a portable.txt with something in it went'
    }
    Test-Case 'a drive of PowerShell''s own' {
        [void][IO.Directory]::CreateDirectory("$tmp\mapped")
        [void](New-PSDrive -Name SfTest -PSProvider FileSystem -Root "$tmp\mapped" -Scope Script)
        Invoke-Install @{ To = 'SfTest:\app'; NoShortcut = $true }
        Test-Installed "$tmp\mapped\app"
        Invoke-Uninstall @{ From = 'SfTest:\app'; Data = 'SfTest:\data' }
        Assert (-not (Test-There "$tmp\mapped\app")) 'the program folder stayed'
    }
    Test-Case 'what is not a folder is refused' {
        foreach ($c in @('HKCU:\Software', 'relative'), @($tmp, 'HKCU:\Software\relative'), @($tmp, '')) {
            Set-Location -LiteralPath $c[0]
            $why = ''
            # Not through Invoke-Install: these are not paths on a disk, and must not become one.
            try { & "$release\install.ps1" -To $c[1] -NoShortcut | Out-Null } catch { $why = "$_" }
            Assert ($why -match 'is not a folder') "-To '$($c[1])' in $($c[0]) gave: $why"
        }
    }
    Test-Case 'the root of a drive' {
        [void][IO.Directory]::CreateDirectory("$tmp\root\sub")
        # Another run may take a letter between the look and the subst, so a refusal means trying the next one.
        $used = [IO.Directory]::GetLogicalDrives() | ForEach-Object { $_[0] }
        foreach ($letter in [char[]]'ZYXWVUTSR' | Where-Object { $_ -notin $used }) {
            subst "${letter}:" "$tmp\root" | Out-Null
            if ($LASTEXITCODE -eq 0) { $script:drive = "${letter}:"; break }
        }
        Assert ([bool]$drive) 'no free drive letter'
        # The current folder of that drive must not be taken for its root.
        Set-Location "$drive\sub"
        Set-Location -LiteralPath $tmp
        Invoke-Install @{ To = "$drive\"; NoShortcut = $true }
        Test-Installed "$tmp\root"
        # Now the root is empty once the program is gone, and it can't be removed like a folder.
        [IO.Directory]::Delete("$tmp\root\sub")
        $said = Invoke-Uninstall @{ From = "$drive\"; Data = "$tmp\no-data" }
        Assert (-not (Test-There "$tmp\root\Seekling.exe")) 'the program stayed'
        Assert ("$said" -eq 'Seekling is removed') "it says: $said"
    }
    Test-Case 'the Start menu entry' {
        $link = "$programs\Seekling.lnk"
        $to = "$tmp\linked [5]"
        Invoke-Install @{ To = "$tmp\other"; NoShortcut = $true }
        Assert (-not (Test-There $link)) '-NoShortcut made one'
        Invoke-Install @{ To = $to }
        $target = (New-Object -ComObject WScript.Shell).CreateShortcut($link).TargetPath
        Assert ($target -eq "$to\Seekling.exe") "it leads to $target"
        Invoke-Uninstall @{ From = "$tmp\other" }
        Assert (Test-There $link) 'the entry of another copy went'
        Invoke-Uninstall @{ From = $to }
        Assert (-not (Test-There $link)) 'the entry stayed'
    }
    Test-Case 'run from inside the folder' {
        $to = "$tmp\inside"
        Invoke-Install @{ To = $to; NoShortcut = $true }
        Set-Location -LiteralPath $to
        Invoke-Uninstall @{ From = '.' } '.\uninstall.ps1'
        Assert (-not (Test-There "$to\Seekling.exe")) 'the program stayed'
    }
    Test-Case 'the installed uninstaller finds its own folder' {
        $to = "$tmp\own folder"
        Invoke-Install @{ To = $to; NoShortcut = $true }
        Assert-Inside "$to\uninstall.ps1", $env:APPDATA, $env:LOCALAPPDATA
        $said = & $shell -NoProfile -ExecutionPolicy RemoteSigned -File "$to\uninstall.ps1" -Data "$tmp\no-data"
        Assert ($LASTEXITCODE -eq 0) "it failed: $said"
        Assert (-not (Test-There $to)) 'the folder stayed'
    }
} finally {
    Set-Location -LiteralPath $was.At
    $env:LOCALAPPDATA = $was.Local; $env:APPDATA = $was.Roaming
    if ($drive) { subst $drive /D }
    if ([IO.Directory]::Exists($tmp)) {
        foreach ($f in [IO.Directory]::GetFiles($tmp, '*', 'AllDirectories')) { [IO.File]::SetAttributes($f, 'Normal') }
        [IO.Directory]::Delete($tmp, $true)
    }
}
if ($failed) { throw "$($failed.Count) checks of the install scripts failed" }
