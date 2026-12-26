<#
.SYNOPSIS
Checks or fixes whitespace. Blood 0.0.23 has no formatter ("formatting is not implemented yet"),
so this covers only line endings, tabs, trailing spaces and the final newline.
#>
param([switch]$Fix)
. "$PSScriptRoot\common.ps1"
$bad = 0
$files = & git -C $Root ls-files --cached --others --exclude-standard -- '*.blood' '*.ps1' '*.md' '.git*' VERSION
foreach ($f in $files) {
    $path = Join-Path $Root $f
    if (-not (Test-Path $path)) { continue }
    $was = [IO.File]::ReadAllText($path)
    $now = ($was -replace "`r`n", "`n") -replace '[ \t]+(?=\n|$)', ''
    if ($f -like '*.blood') { $now = $now -replace "`t", '    ' }
    $now = $now.TrimEnd("`n") + "`n"
    if ($now -cne $was) {
        $bad++
        if ($Fix) { [IO.File]::WriteAllText($path, $now); "fixed $f" } else { "whitespace: $f" }
    }
}
if ($bad -and -not $Fix) { throw "$bad files need scripts\format.ps1 -Fix" }
"$(@($files).Count) files checked for whitespace (Blood has no formatter yet)"
