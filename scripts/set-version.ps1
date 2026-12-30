<#
.SYNOPSIS
Sets the version of Seekling in VERSION, from which the programs take it, and starts its section in CHANGELOG.md.
.PARAMETER Version
New semantic version, for example '0.2.1'.
.PARAMETER DryRun
Shows which files would change without writing them.
#>
param(
    [Parameter(Mandatory)][ValidatePattern('^\d+\.\d+\.\d+$')][string]$Version,
    [switch]$DryRun
)
$ErrorActionPreference = 'Stop'
$Root = Split-Path $PSScriptRoot

$path = Join-Path $Root 'VERSION'
if ([IO.File]::ReadAllText($path).Trim() -eq $Version) { 'unchanged VERSION' }
elseif ($DryRun) { "would update VERSION -> $Version" }
else { [IO.File]::WriteAllText($path, "$Version`n"); "updated VERSION -> $Version" }

$clPath = Join-Path $Root 'CHANGELOG.md'
$cl = [IO.File]::ReadAllText($clPath)
if ($cl -notmatch "(?m)^## $([regex]::Escape($Version))\s*$") {
    $now = $cl -replace "(?m)^(# Changelog\r?\n\r?\n)", "`$1## $Version`n`n- TODO: summarize changes.`n`n"
    $now = $now -replace "`r`n", "`n"
    if ($DryRun) { "would add section '## $Version' to CHANGELOG.md" } else {
        [IO.File]::WriteAllText($clPath, $now)
        "added section '## $Version' to CHANGELOG.md"
    }
} else {
    "CHANGELOG.md already has section '## $Version'"
}
