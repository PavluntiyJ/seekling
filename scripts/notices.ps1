<#
.SYNOPSIS
Writes THIRD-PARTY-NOTICES.md: res\notices.md, and the license of every library that Cargo builds into the programs.
.PARAMETER Check
Changes nothing, and fails if the file is not what this would write.
#>
param([switch]$Check)
. "$PSScriptRoot\common.ps1"
function Get-FromCargo([string[]]$Arguments) {
    $out = & cargo @Arguments --locked --manifest-path (Join-Path $Root 'Cargo.toml')
    if ($LASTEXITCODE -ne 0) { throw "cargo $($Arguments[0]) failed" }
    $out
}
# Libraries that only tests and build scripts use are not in the programs.
$used = @(Get-FromCargo tree, '-e', normal, '--prefix', none, '--format', '{p}', '--target', x86_64-pc-windows-msvc, '--target', x86_64-unknown-linux-gnu |
        ForEach-Object { if ($_ -match '^(\S+) v(\S+)') { "$($Matches[1]) $($Matches[2])" } } | Sort-Object -Unique)
$encoding = [Console]::OutputEncoding
try {
    [Console]::OutputEncoding = [Text.UTF8Encoding]::new($false)
    $all = Get-FromCargo metadata, '--format-version', 1 | ConvertFrom-Json -Depth 100
} finally { [Console]::OutputEncoding = $encoding }
# Many have the same text, so each text is printed once, below the names of all that have it.
$texts = [ordered]@{}
foreach ($p in $all.packages | Where-Object { $_.source -and "$($_.name) $($_.version)" -in $used } | Sort-Object { $_.name }) {
    if ($p.license -notmatch '\bMIT\b') { throw "$($p.name) is under $($p.license). Look at it, and add it to scripts\notices.ps1." }
    $file = Get-ChildItem -LiteralPath (Split-Path $p.manifest_path) -File | Where-Object Name -Match '^licen[sc]e([-.]mit)?(\.md|\.txt)?$' | Sort-Object { $_.Name -notmatch 'mit' } | Select-Object -First 1
    if (-not $file) { throw "$($p.name) $($p.version) has no file with its MIT license" }
    $lines = [IO.File]::ReadAllText($file.FullName) -split '\r?\n' | ForEach-Object { $_.TrimEnd() }
    $text = ($lines -join "`n").Trim("`n")
    if ($text -notmatch 'Permission is hereby granted') { throw "$($file.FullName) is not the MIT license" }
    if (-not $texts.Contains($text)) { $texts[$text] = @() }
    if ($p.name -notin $texts[$text]) { $texts[$text] += $p.name }
}
if (-not $texts.Count) { throw 'Cargo names no libraries' }
$now = ([IO.File]::ReadAllText((Join-Path $Root 'res\notices.md')) -replace "`r`n", "`n")
foreach ($t in $texts.Keys) { $now += "`n## $($texts[$t] -join ', ')`n`n``````text`n$t`n```````n" }
$path = Join-Path $Root 'THIRD-PARTY-NOTICES.md'
$was = if (Test-Path -LiteralPath $path) { [IO.File]::ReadAllText($path) -replace "`r`n", "`n" } else { '' }
if ($was -ceq $now) { 'THIRD-PARTY-NOTICES.md names every library in the programs' }
elseif ($Check) { throw 'THIRD-PARTY-NOTICES.md is out of date. Run scripts\notices.ps1.' }
else { [IO.File]::WriteAllText($path, $now); 'wrote THIRD-PARTY-NOTICES.md' }
