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
Invoke-Tool blood (@('build', 'app.main', '-o', 'build/bin/SwiftFind.exe') + $mode)
& "$PSScriptRoot\resources.ps1" "$Bin\sf.exe" "SwiftFind command line"
& "$PSScriptRoot\resources.ps1" "$Bin\SwiftFind.exe" "SwiftFind" -Window
