<#
.SYNOPSIS
Sets the SwiftFind release version consistently across VERSION, src\app\core.blood,
src\app\package.blood, src\cli\package.blood, and CHANGELOG.md.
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

$edits = @(
    @{ Path = 'VERSION'; Match = '^\d+\.\d+\.\d+\s*$'; Replace = "$Version`n" }
    @{ Path = 'src\app\core.blood'; Match = 'pub const VERSION: str = "[^"]+"'; Replace = "pub const VERSION: str = `"$Version`"" }
    @{ Path = 'src\app\package.blood'; Match = 'version: "[^"]+"'; Replace = "version: `"$Version`"" }
    @{ Path = 'src\cli\package.blood'; Match = 'version: "[^"]+"'; Replace = "version: `"$Version`"" }
)

foreach ($e in $edits) {
    $full = Join-Path $Root $e.Path
    $was = [IO.File]::ReadAllText($full)
    if ($was -notmatch $e.Match) { throw "Pattern did not match in $($e.Path)" }
    $now = ([regex]::Replace($was, $e.Match, $e.Replace, 1)) -replace "`r`n", "`n"
    if ($now -cne $was) {
        if ($DryRun) { "would update $($e.Path) -> $Version" } else {
            [IO.File]::WriteAllText($full, $now)
            "updated $($e.Path) -> $Version"
        }
    } else {
        "unchanged $($e.Path)"
    }
}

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
