<#
.SYNOPSIS
Deletes build output and reports.
.PARAMETER All
Also deletes the downloaded toolchain and Blood's cache.
#>
param([switch]$All)
. "$PSScriptRoot\common.ps1"
$dirs = @('build', 'dist', 'reports')
if ($All) { $dirs += '.blood', '.toolchain' }
foreach ($d in $dirs) {
    $p = Join-Path $Root $d
    if (Test-Path $p) { Remove-Item -Recurse -Force $p; "deleted $d" }
}
