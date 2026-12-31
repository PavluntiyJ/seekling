<#
.SYNOPSIS
Compiles the installer from an unpacked release into one .exe. Needs Inno Setup 7.1; CONTRIBUTING.md says how to get it.
.PARAMETER Stage
The folder with the files of the release.
.PARAMETER To
The .exe to write.
.PARAMETER Define
Other names and folders, for a test.
#>
param([Parameter(Mandatory)][string]$Stage, [Parameter(Mandatory)][string]$To, [hashtable]$Define = @{})
. "$PSScriptRoot\common.ps1"
$iscc = @("$env:LOCALAPPDATA\Programs", $env:ProgramFiles, ${env:ProgramFiles(x86)} | Where-Object { $_ } |
        ForEach-Object { Join-Path $_ 'Inno Setup 7\ISCC.exe' } | Where-Object { Test-Path -LiteralPath $_ })[0]
if (-not $iscc) { throw 'Inno Setup 7 is missing. CONTRIBUTING.md says how to install it.' }
# The compiler takes paths from the folder of its script.
$Stage = $PSCmdlet.GetUnresolvedProviderPathFromPSPath($Stage)
$To = $PSCmdlet.GetUnresolvedProviderPathFromPSPath($To)
$all = @{ AppVersion = $Version; Stage = $Stage; OutputTo = Split-Path $To; OutputName = [IO.Path]::GetFileNameWithoutExtension($To) } + $Define
$out = & $iscc /Q @($all.GetEnumerator() | ForEach-Object { "/D$($_.Key)=$($_.Value)" }) "$Root\packaging\windows\seekling.iss" 2>&1 | ForEach-Object { "$_" }
if ($LASTEXITCODE -ne 0) { throw "The installer did not compile:`n$($out -join "`n")" }
# Nothing it warns about is meant.
if ($out -match '(?i)warning') { throw "The installer compiled with warnings:`n$($out -join "`n")" }
Get-Item -LiteralPath $To
