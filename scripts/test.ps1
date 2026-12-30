<#
.SYNOPSIS
Runs the tests. Tests that touch files use temporary folders of their own.
.PARAMETER Suite
Only those of one package.
.PARAMETER Runs
How many random cases each property test tries. The tests have a number of their own.
#>
param([ValidateSet('all', 'engine', 'native', 'app', 'cli')][string]$Suite = 'all', [ValidateRange(0, 1000000)][int]$Runs = 0)
. "$PSScriptRoot\common.ps1"
$which = if ($Suite -eq 'all') { @() } else { @('-p', "seekling-$Suite") }
$was = $env:SEEKLING_RUNS
try {
    if ($Runs) { $env:SEEKLING_RUNS = $Runs }
    Invoke-Tool cargo (@('test', '--locked') + $which)
} finally { $env:SEEKLING_RUNS = $was }
