<#
.SYNOPSIS
Removes SwiftFind, its Start menu entry, its settings and its indexes.
.PARAMETER KeepData
Keeps the settings and indexes.
#>
param([string]$From = $PSScriptRoot, [string]$Data = "$env:LOCALAPPDATA\SwiftFind", [switch]$KeepData)
$ErrorActionPreference = 'Stop'
if (-not (Test-Path "$From\SwiftFind.exe")) { throw "SwiftFind is not in $From" }
$running = Get-Process SwiftFind -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq "$From\SwiftFind.exe" }
if ($running) { throw 'SwiftFind is running. Quit it first.' }
# Only what the installer and the app put there, so nothing else in these folders is touched.
foreach ($f in 'SwiftFind.exe', 'sf.exe', 'vcruntime140.dll', 'README.md', 'QUERY.md', 'CHANGELOG.md', 'THIRD-PARTY-NOTICES.md', 'BLOOD-LICENSE.txt', 'uninstall.ps1') { Remove-Item "$From\$f" -Force -ErrorAction SilentlyContinue }
$link = "$env:APPDATA\Microsoft\Windows\Start Menu\Programs\SwiftFind.lnk"
if ((Test-Path $link) -and (New-Object -ComObject WScript.Shell).CreateShortcut($link).TargetPath -eq "$From\SwiftFind.exe") { Remove-Item $link }
if (-not $KeepData -and (Test-Path $Data)) { Remove-Item "$Data\*.sfidx", "$Data\settings.ini" -Force -ErrorAction SilentlyContinue }
foreach ($d in $From, $Data) { if ((Test-Path $d) -and -not (Get-ChildItem $d -Force)) { Remove-Item $d } }
'SwiftFind is removed'
