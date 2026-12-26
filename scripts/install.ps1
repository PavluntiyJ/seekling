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
$files = 'SwiftFind.exe', 'sf.exe', 'README.md', 'QUERY.md', 'CHANGELOG.md', 'THIRD-PARTY-NOTICES.md', 'BLOOD-LICENSE.txt', 'uninstall.ps1'
$To = [IO.Path]::GetFullPath($To, (Get-Location).Path).TrimEnd('\')
foreach ($f in $files) { if (-not (Test-Path "$PSScriptRoot\$f")) { throw "$f is missing. Run this from the unpacked release." } }
New-Item -ItemType Directory -Force $To | Out-Null
foreach ($f in $files) { Copy-Item "$PSScriptRoot\$f" $To -Force }
if (-not $NoShortcut) {
    $link = (New-Object -ComObject WScript.Shell).CreateShortcut("$env:APPDATA\Microsoft\Windows\Start Menu\Programs\SwiftFind.lnk")
    $link.TargetPath = "$To\SwiftFind.exe"
    $link.Save()
}
"SwiftFind is in $To"
