<#
.SYNOPSIS
Starts the built programs and checks that they work, with made-up data only.
#>
. "$PSScriptRoot\common.ps1"
$sf = "$Bin\sf.exe"
$help = ($null | & $sf help) -join "`n"
if ($LASTEXITCODE -ne 0 -or $help -notmatch 'sf search') { throw 'sf help failed' }
$tmp = Join-Path ([IO.Path]::GetTempPath()) "swiftfind-smoke-$PID"
New-Item -ItemType Directory $tmp | Out-Null
try {
    [IO.File]::WriteAllBytes("$tmp\bad.sfidx", [byte[]](1..200))
    $out = ($null | & $sf search "$tmp\bad.sfidx" x 2>&1) -join "`n"
    if ($LASTEXITCODE -ne 1 -or $out -notmatch 'bad index file') { throw "a damaged index was not refused: $out" }
    'sf runs and refuses a damaged index'
} finally { Remove-Item -Recurse -Force $tmp }
