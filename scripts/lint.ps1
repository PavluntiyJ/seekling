<#
.SYNOPSIS
Runs Blood's type, ownership and lint checks. Any lint, even advice, is a failure.
#>
. "$PSScriptRoot\common.ps1"
Invoke-Tool blood @('check')
Push-Location $Root
try { $out = $null | & blood lint 2>&1 | ForEach-Object { "$_" } } finally { Pop-Location }
$code = $LASTEXITCODE
$found = @($out | Where-Object { $_ -match 'lint\[' })
$found
if ($code -ne 0 -or $found.Count) { throw "$($found.Count) lints (exit code $code)" }
'no lints'
