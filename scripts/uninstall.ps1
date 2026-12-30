<#
.SYNOPSIS
Removes Seekling, its Start menu entry, its settings and its indexes.
.PARAMETER KeepData
Keeps the settings and indexes, and the portable.txt that makes a portable copy find them again.
.PARAMETER Data
The data folder, if it is neither the usual one nor that of a portable copy.
#>
param([string]$From = $PSScriptRoot, [string]$Data, [switch]$KeepData)
$ErrorActionPreference = 'Stop'
# The full path, taken from PowerShell's current folder. Windows PowerShell 5.1 has no GetFullPath with a base.
function Resolve-Folder([string]$Path) {
    if (-not $Path) { throw 'An empty path is not a folder' }
    $provider = $null; $drive = $null
    $full = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Path, [ref]$provider, [ref]$drive)
    if ($provider.Name -ne 'FileSystem') { throw "$Path is not a folder" }
    $full = [IO.Path]::GetFullPath($full).TrimEnd('\')
    # "C:" alone would mean the current folder of that drive.
    if ($full.EndsWith(':')) { "$full\" } else { $full }
}
$From = Resolve-Folder $From
# Paths are taken literally: a folder named app[1] must not stand for its neighbour app1.
if (-not $Data) { $Data = if (Test-Path -LiteralPath "$From\portable.txt") { [IO.Path]::Combine($From, 'data') } else { "$env:LOCALAPPDATA\Seekling" } }
$Data = Resolve-Folder $Data
$exe = [IO.Path]::Combine($From, 'Seekling.exe')
if (-not (Test-Path -LiteralPath $exe)) { throw "Seekling is not in $From" }
$running = Get-Process Seekling -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $exe }
if ($running) { throw 'Seekling is running. Quit it first.' }
# Only what the installer and the app put there, so nothing else in these folders is touched.
foreach ($f in 'Seekling.exe', 'sf.exe', 'vcruntime140.dll', 'README.md', 'QUERY.md', 'CHANGELOG.md', 'THIRD-PARTY-NOTICES.md', 'BLOOD-LICENSE.txt', 'UNICODE-LICENSE.txt', 'LICENSE.txt', 'uninstall.ps1') {
    Remove-Item -LiteralPath ([IO.Path]::Combine($From, $f)) -Force -ErrorAction SilentlyContinue
}
$link = "$env:APPDATA\Microsoft\Windows\Start Menu\Programs\Seekling.lnk"
if ((Test-Path -LiteralPath $link) -and (New-Object -ComObject WScript.Shell).CreateShortcut($link).TargetPath -eq $exe) { Remove-Item -LiteralPath $link }
# Starting with Windows, if it was this copy that did.
$run = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'
$values = Get-Item -LiteralPath $run -ErrorAction SilentlyContinue
foreach ($name in @(if ($values) { $values.GetValueNames() })) {
    if ($name -like 'Seekling*' -and "$($values.GetValue($name))".StartsWith("`"$exe`" ", [StringComparison]::OrdinalIgnoreCase)) { Remove-ItemProperty -LiteralPath $run -Name $name }
}
if (-not $KeepData -and (Test-Path -LiteralPath $Data)) {
    # A file is written as <name>.<process>.tmp and then renamed. Up to 0.2.1 that was .<name>.blood-tmp-<number>.
    Get-ChildItem -LiteralPath $Data -File -Force |
        Where-Object { $_.Name -like '*.sfidx' -or $_.Name -match '(\.sfidx|^settings\.ini|^runs\.txt)\.[0-9]+\.tmp$' -or $_.Name -in 'settings.ini', 'runs.txt' -or $_.Name -like '.*.sfidx.blood-tmp-*' -or $_.Name -like '.settings.ini.blood-tmp-*' -or $_.Name -like '.runs.txt.blood-tmp-*' } |
        ForEach-Object { Remove-Item -LiteralPath $_.FullName -Force -ErrorAction SilentlyContinue }
}
$portable = [IO.Path]::Combine($From, 'portable.txt')
if (-not $KeepData -and (Test-Path -LiteralPath $portable) -and (Get-Item -LiteralPath $portable -Force).Length -eq 0) { Remove-Item -LiteralPath $portable -Force }
foreach ($d in $Data, $From) {
    # The root of a drive stays.
    if ($d -eq [IO.Path]::GetPathRoot($d) -or -not (Test-Path -LiteralPath $d) -or (Get-ChildItem -LiteralPath $d -Force)) { continue }
    # A folder someone is standing in can't go. Everything else is done by now.
    try { Remove-Item -LiteralPath $d } catch { "The empty folder $d is in use and stays" }
}
'Seekling is removed'
