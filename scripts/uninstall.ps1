<#
.SYNOPSIS
Removes SwiftFind, its Start menu entry, its settings and its indexes.
.PARAMETER KeepData
Keeps the settings and indexes.
.PARAMETER Data
The data folder, if it is neither the usual one nor that of a portable copy.
#>
param([string]$From = $PSScriptRoot, [string]$Data, [switch]$KeepData)
$ErrorActionPreference = 'Stop'
$here = (Get-Location).Path
$From = [IO.Path]::GetFullPath($From, $here).TrimEnd('\')
if (-not $Data) { $Data = if (Test-Path "$From\portable.txt") { "$From\data" } else { "$env:LOCALAPPDATA\SwiftFind" } }
$Data = [IO.Path]::GetFullPath($Data, $here).TrimEnd('\')
if (-not (Test-Path "$From\SwiftFind.exe")) { throw "SwiftFind is not in $From" }
$running = Get-Process SwiftFind -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq "$From\SwiftFind.exe" }
if ($running) { throw 'SwiftFind is running. Quit it first.' }
# Only what the installer and the app put there, so nothing else in these folders is touched.
foreach ($f in 'SwiftFind.exe', 'sf.exe', 'vcruntime140.dll', 'README.md', 'QUERY.md', 'CHANGELOG.md', 'THIRD-PARTY-NOTICES.md', 'BLOOD-LICENSE.txt', 'uninstall.ps1') { Remove-Item "$From\$f" -Force -ErrorAction SilentlyContinue }
$link = "$env:APPDATA\Microsoft\Windows\Start Menu\Programs\SwiftFind.lnk"
if ((Test-Path $link) -and (New-Object -ComObject WScript.Shell).CreateShortcut($link).TargetPath -eq "$From\SwiftFind.exe") { Remove-Item $link }
if (-not $KeepData -and (Test-Path $Data)) { Remove-Item "$Data\*.sfidx", "$Data\settings.ini", "$Data\.*.sfidx.blood-tmp-*", "$Data\.settings.ini.blood-tmp-*" -Force -ErrorAction SilentlyContinue }
if ((Test-Path "$From\portable.txt") -and (Get-Item "$From\portable.txt").Length -eq 0) { Remove-Item "$From\portable.txt" }
foreach ($d in $Data, $From) { if ((Test-Path $d) -and -not (Get-ChildItem $d -Force)) { Remove-Item $d } }
'SwiftFind is removed'
