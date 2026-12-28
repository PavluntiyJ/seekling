<#
.SYNOPSIS
Copies SwiftFind to your user folder and adds it to the Start menu. Needs no administrator rights.
.PARAMETER To
Where to put it.
.PARAMETER NoShortcut
Leaves the Start menu alone.
#>
param([string]$To = "$env:LOCALAPPDATA\Programs\SwiftFind", [switch]$NoShortcut)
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
$files = 'SwiftFind.exe', 'sf.exe', 'README.md', 'QUERY.md', 'CHANGELOG.md', 'THIRD-PARTY-NOTICES.md', 'BLOOD-LICENSE.txt', 'UNICODE-LICENSE.txt', 'LICENSE.txt', 'uninstall.ps1'
$To = Resolve-Folder $To
# Paths are taken literally: [ and ] in a folder name are not wildcards.
foreach ($f in $files) { if (-not (Test-Path -LiteralPath ([IO.Path]::Combine($PSScriptRoot, $f)))) { throw "$f is missing. Run this from the unpacked release." } }
[void][IO.Directory]::CreateDirectory($To)
foreach ($f in $files) { Copy-Item -LiteralPath ([IO.Path]::Combine($PSScriptRoot, $f)) -Destination $To -Force }
if (-not $NoShortcut) {
    $link = (New-Object -ComObject WScript.Shell).CreateShortcut("$env:APPDATA\Microsoft\Windows\Start Menu\Programs\SwiftFind.lnk")
    $link.TargetPath = [IO.Path]::Combine($To, 'SwiftFind.exe')
    $link.Save()
}
"SwiftFind is in $To"
