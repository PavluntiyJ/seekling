<#
.SYNOPSIS
Puts one bug at a time into a copy of the engine and checks that its tests notice.
.DESCRIPTION
Needs cargo-mutants: cargo install --locked cargo-mutants
It works in a temporary folder; the real source is never changed. The list of what went unnoticed is in reports\mutants.out\missed.txt.
Only the engine is changed, since it touches nothing outside of itself. A bug in the other packages could do harm to real files.
.PARAMETER Since
Only code that is different from this commit gets bugs, uncommitted changes included.
.PARAMETER All
All of the engine, which takes many hours.
.PARAMETER Shard
A part of all, such as 3/40 for the fourth of forty.
.PARAMETER Jobs
How many to run at once.
#>
param([string]$Since = 'origin/main', [switch]$All, [string]$Shard, [ValidateRange(1, 64)][int]$Jobs = 4)
. "$PSScriptRoot\common.ps1"
New-Item -ItemType Directory -Force $Reports | Out-Null
$arguments = @('mutants', '-p', 'seekling-engine', '--jobs', "$Jobs", '--output', $Reports)
if ($Shard) { $arguments += '--shard', $Shard }
elseif (-not $All) {
    $diff = Join-Path $Reports 'mutants.diff'
    & git -C $Root diff "--output=$diff" $Since -- crates/seekling-engine
    if ($LASTEXITCODE -ne 0) { throw "git knows no $Since" }
    if (-not (Get-Item -LiteralPath $diff).Length) { "The engine is the same as in $Since"; return }
    $arguments += '--in-diff', $diff
}
Invoke-Tool cargo $arguments
