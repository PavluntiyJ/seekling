<#
.SYNOPSIS
Runs the tests. Tests that touch files use temporary folders of their own.
.PARAMETER Seeds
Also runs the property tests with this many seeds.
#>
param([ValidateSet('all', 'engine', 'native', 'app')][string]$Suite = 'all', [int]$Seeds = 0)
. "$PSScriptRoot\common.ps1"
$suites = if ($Suite -eq 'all') { @('engine', 'native', 'app') } else { @($Suite) }
foreach ($s in $suites) {
    if (-not (Test-Path (Join-Path $Root "src\$s"))) { continue }
    Invoke-Tool blood @('test', $s, '--all-reaching')
}
if ($Seeds -gt 0) {
    foreach ($k in 'agree with', 'no byte string can crash', 'no contents behind', 'goes unnoticed', 'cut a file off') { Invoke-Tool blood @('test', 'engine', '-k', $k, '--seeds', "$Seeds") }
    # These change real files, so fewer will do.
    Invoke-Tool blood @('test', 'native', '-k', 'equal to a fresh scan', '--seeds', "$([Math]::Min($Seeds, 40))")
}
