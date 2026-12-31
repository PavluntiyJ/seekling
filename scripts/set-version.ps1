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
# What was noted since the last release belongs to this one.
$cl = [IO.File]::ReadAllText($clPath)
$now = $cl -replace '(?m)^## Unreleased(?=\r?$)', "## $Version"
if ($now -cne $cl -and $cl -notmatch "(?m)^## $([regex]::Escape($Version))\s*$") {
    if (-not $DryRun) { [IO.File]::WriteAllText($clPath, $now) }
    "$(if ($DryRun) { 'would name' } else { 'named' }) section '## Unreleased' of CHANGELOG.md '## $Version'"
    return
}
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
