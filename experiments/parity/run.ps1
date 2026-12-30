<#
.SYNOPSIS
Asks the Blood engine and the Rust engine the same questions and shows where the answers differ.
.PARAMETER Questions
A file with questions. Without it, one is made: `cargo test` writes it from what the tests are made of.
.PARAMETER Seed
Another number makes other questions.
#>
param([string]$Questions, [int]$Seed = 2026)
. "$PSScriptRoot\..\..\scripts\common.ps1"
$dir = Join-Path $Root 'build\parity'
New-Item -ItemType Directory -Force "$dir\src\parity" | Out-Null
# A workspace of its own, so that the one of the program stays as it is.
Copy-Item "$Root\workspace.blood", "$Root\package.lock" $dir
Copy-Item "$Root\src\engine" "$dir\src" -Recurse -Force
Copy-Item "$PSScriptRoot\*.blood" "$dir\src\parity"
Push-Location $dir
try {
    $null | & blood build parity.main -o answers.exe
    if ($LASTEXITCODE -ne 0) { throw 'The Blood half did not build.' }
} finally { Pop-Location }
Push-Location $Root
try {
    if (-not $Questions) {
        $Questions = "$dir\questions.bin"
        $env:SEEKLING_QUESTIONS = $Questions
        $env:SEEKLING_SEED = $Seed
        cargo test --quiet -p seekling-engine write_questions -- --ignored
        $env:SEEKLING_QUESTIONS = $env:SEEKLING_SEED = $null
        if ($LASTEXITCODE -ne 0) { throw 'The questions were not made.' }
    }
    cargo build --quiet --release -p seekling-engine --example answers
    if ($LASTEXITCODE -ne 0) { throw 'The Rust half did not build.' }
    & "$dir\answers.exe" $Questions > "$dir\blood.txt"
    if ($LASTEXITCODE -ne 0) { throw 'The Blood half failed.' }
    & "$Root\target\release\examples\answers.exe" $Questions > "$dir\rust.txt"
    if ($LASTEXITCODE -ne 0) { throw 'The Rust half failed.' }
} finally { Pop-Location }
$blood = [IO.File]::ReadAllLines("$dir\blood.txt")
$rust = [IO.File]::ReadAllLines("$dir\rust.txt")
if ($blood.Count -ne $rust.Count) { throw "$($blood.Count) answers from Blood, $($rust.Count) from Rust" }
$differ = @(for ($i = 0; $i -lt $blood.Count; $i++) { if ($blood[$i] -cne $rust[$i]) { $i } })
# In a long batch of events the Blood version leaves a file in the index when a folder took its place, and is
# wrong from then on until the next index. Every such question says what is on the disk, so both know whether they are right.
$known = @($differ | Where-Object {
        $blood[$_] -cmatch '^\d+ D wrong ' -and $rust[$_] -cmatch '^\d+ D right '
    })
$differ = @($differ | Where-Object { $_ -notin $known })
$differ | Select-Object -First 20 | ForEach-Object { "Blood: $($blood[$_])"; "Rust:  $($rust[$_])" }
"$($blood.Count) questions, $($differ.Count) different answers, and $($known.Count) for a known mistake of the Blood version"
if ($differ) { exit 1 }
