<#
.SYNOPSIS
Deletes build output and reports.
.PARAMETER All
Also deletes what cargo has built, so that the next build takes minutes.
#>
param([switch]$All)
. "$PSScriptRoot\common.ps1"
$dirs = @('build', 'dist', 'reports')
if ($All) { $dirs += 'target', 'fuzz\target' }
foreach ($d in $dirs) {
    $p = Join-Path $Root $d
    if (Test-Path -LiteralPath $p) { Remove-Item -LiteralPath $p -Recurse -Force; "deleted $d" }
}
