<#
.SYNOPSIS
Builds build\bin\sf.exe and build\bin\SwiftFind.exe.
.PARAMETER Dev
Builds without optimization, which is quicker.
#>
param([switch]$Dev)
. "$PSScriptRoot\common.ps1"
New-Item -ItemType Directory -Force $Bin | Out-Null
$mode = if ($Dev) { @('--dev') } else { @() }
Invoke-Tool blood (@('build', 'cli.main', '-o', 'build/bin/sf.exe') + $mode)
if (Test-Path (Join-Path $Root 'src\app')) {
    Invoke-Tool blood (@('build', 'app.main', '-o', 'build/bin/SwiftFind.exe') + $mode)
}
