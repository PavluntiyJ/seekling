<#
.SYNOPSIS
Times made-up indexes and compares the 100k and 1M results with bench\baseline.json.
.PARAMETER Rows
Index sizes. 10,000,000 rows need about 3 GB of memory.
.PARAMETER Update
Makes these results the new baseline.
#>
param([ValidateRange(1, 100000000)][long[]]$Rows = @(100000, 1000000, 5000000, 10000000), [switch]$Update, [double]$Slack = 1.6)
. "$PSScriptRoot\common.ps1"
New-Item -ItemType Directory -Force $Reports | Out-Null
$all = [ordered]@{}
# sf writes UTF-8. PowerShell reads it in the code page of the console, which garbled the query in Cyrillic letters.
$encoding = [Console]::OutputEncoding
try {
    [Console]::OutputEncoding = [Text.UTF8Encoding]::new($false)
    foreach ($n in $Rows) {
        "`n$n rows"
        $out = $null | & "$Bin\sf.exe" bench $n
        if ($LASTEXITCODE -ne 0) { throw "the benchmark failed at $n rows" }
        $r = [ordered]@{}
        foreach ($line in $out) {
            $line
            $w = $line -split ' '
            $r[$w[0]] = [double]$w[1]
        }
        $all["$n"] = $r
    }
} finally { [Console]::OutputEncoding = $encoding }
$cpu = (Get-CimInstance Win32_Processor | Select-Object -First 1).Name.Trim()
$report = [ordered]@{ version = $Version; when = (Get-Date).ToString('s'); cpu = $cpu; units = 'ms, or KB for file, columns and memory'; results = $all }
$report | ConvertTo-Json -Depth 5 | Set-Content (Join-Path $Reports 'benchmark.json')
$base = Join-Path $Root 'bench\baseline.json'
if ($Update) {
    New-Item -ItemType Directory -Force (Split-Path $base) | Out-Null
    $report | ConvertTo-Json -Depth 5 | Set-Content $base
    "`nbaseline updated"
    return
}
if (-not (Test-Path $base)) { throw 'There is no bench\baseline.json. Run this with -Update once.' }
$old = Get-Content -Raw $base | ConvertFrom-Json -AsHashtable
if ($old.cpu -ne $cpu) { "`nNOT COMPARED: the baseline comes from another processor ($($old.cpu))"; return }
$worse = 0
foreach ($n in $all.Keys) {
    if (-not $old.results.ContainsKey($n)) { continue }
    foreach ($k in $all[$n].Keys) {
        $was = $old.results[$n][$k]
        # Below a millisecond, noise is larger than any change worth stopping for.
        if ($null -ne $was -and $all[$n][$k] -gt [Math]::Max($was * $Slack, $was + 1)) { $worse++; "SLOWER at $n rows: $k was $was, now $($all[$n][$k])" }
    }
}
if ($worse) { throw "$worse results are worse than the baseline" }
"`nno result is worse than the baseline from $($old.cpu) (limit: $Slack times)"
