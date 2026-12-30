<#
.SYNOPSIS
Checks or fixes the format: rustfmt for Rust, and for scripts and documents line endings, trailing spaces and the final newline.
#>
param([switch]$Fix)
. "$PSScriptRoot\common.ps1"
foreach ($manifest in 'Cargo.toml', 'fuzz/Cargo.toml') { Invoke-Tool cargo (@('fmt', '--manifest-path', $manifest) + @(if (-not $Fix) { '--check' })) }
$bad = 0
$files = & git -C $Root ls-files --cached --others --exclude-standard -- '*.ps1' '*.sh' '*.md' '*.toml' '*.yml' '.git*' VERSION
foreach ($f in $files) {
    $path = Join-Path $Root $f
    if (-not (Test-Path -LiteralPath $path)) { continue }
    $was = [IO.File]::ReadAllText($path)
    $now = (($was -replace "`r`n", "`n") -replace '[ \t]+(?=\n|$)', '').TrimEnd("`n") + "`n"
    if ($now -cne $was) {
        $bad++
        if ($Fix) { [IO.File]::WriteAllText($path, $now); "fixed $f" } else { "whitespace: $f" }
    }
}
if ($bad -and -not $Fix) { throw "$bad files need scripts\format.ps1 -Fix" }
"rustfmt has nothing to say, and $(@($files).Count) other files were checked for whitespace"
