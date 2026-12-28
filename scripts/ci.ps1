<#
.SYNOPSIS
Every local check, in order, stopping at the first failure. Exit code 0 means all of them passed;
otherwise it is the number of the stage that failed. Writes reports\ci.json and one log per stage.
.PARAMETER Quick
Stops after the tests: no property sweep, release build or benchmark.
#>
param([switch]$Quick)
. "$PSScriptRoot\common.ps1"
New-Item -ItemType Directory -Force $Reports | Out-Null
$stages = @(
    @{ Name = 'toolchain'; Run = { Assert-Toolchain; 'Blood and LLVM are the pinned versions' } }
    @{ Name = 'format'; Run = { & "$PSScriptRoot\format.ps1" } }
    @{ Name = 'lint'; Run = { & "$PSScriptRoot\lint.ps1" } }
    @{ Name = 'privacy'; Run = {
            $bad = @(& git -C $Root ls-files | Where-Object { $_ -match '\.sfidx|^build/|^dist/|^reports/|^\.toolchain/|(^|/)settings\.ini$|(^|/)portable\.txt$' })
            if ($bad) { throw "These must not be committed: $($bad -join ', ')" }
            $range = 'HEAD'
            $hasMain = (& git -C $Root rev-parse --verify origin/main 2>$null)
            if ($LASTEXITCODE -eq 0 -and $hasMain) { $range = 'origin/main..HEAD' }
            $commits = @(& git -C $Root log $range --format='%h|%an|%ae|%cn|%ce' 2>$null)
            $ownerBad = @()
            $extWarn = @()
            $allowedEmail = '(@users\.noreply\.github\.com$|@noreply\.anthropic\.com$|^renovate\[bot\]@|^github-actions\[bot\]@|^dependabot\[bot\]@)'
            foreach ($line in $commits) {
                if (-not $line) { continue }
                $parts = $line -split '\|', 5
                if ($parts.Count -lt 5) { continue }
                $sha, $an, $ae, $cn, $ce = $parts
                foreach ($pair in @(@($an, $ae), @($cn, $ce))) {
                    $who, $mail = $pair[0], $pair[1]
                    if ($mail -and ($mail -notmatch $allowedEmail)) {
                        if ($who -eq 'PavluntiyJ') { $ownerBad += "$sha ($who <$mail>)" }
                        else { $extWarn += "$sha ($who <$mail>)" }
                    }
                }
            }
            if ($extWarn) { Write-Warning "External contributor commit(s) use non-noreply email: $($extWarn -join '; ')" }
            if ($ownerBad) { throw "Owner commit(s) must use a GitHub noreply email: $($ownerBad -join '; ')" }
            'no indexes, outputs or leaked owner emails'
        } }
    @{ Name = 'engine tests'; Run = { & "$PSScriptRoot\test.ps1" -Suite engine } }
    @{ Name = 'integration tests'; Run = { & "$PSScriptRoot\test.ps1" -Suite native } }
    @{ Name = 'app tests'; Run = { & "$PSScriptRoot\test.ps1" -Suite app } }
    @{ Name = 'install scripts'; Run = {
            # They are shipped to users, who may have only Windows PowerShell 5.1.
            foreach ($shell in 'powershell', 'pwsh') {
                & $shell -NoProfile -ExecutionPolicy RemoteSigned -File "$PSScriptRoot\install-test.ps1"
                if ($LASTEXITCODE -ne 0) { throw "install-test.ps1 failed under $shell" }
            }
        } }
)
if (-not $Quick) {
    $stages += @(
        @{ Name = 'property tests'; Run = { & "$PSScriptRoot\test.ps1" -Suite engine -Seeds 150 } }
        @{ Name = 'release build'; Run = { & "$PSScriptRoot\build.ps1" } }
        @{ Name = 'smoke'; Run = { & "$PSScriptRoot\smoke.ps1" } }
        @{ Name = 'window'; Run = { & "$PSScriptRoot\ui.ps1" } }
        @{ Name = 'actions'; Run = { & "$PSScriptRoot\actions.ps1" } }
        @{ Name = 'performance'; Run = { & "$PSScriptRoot\benchmark.ps1" -Rows 100000, 1000000 } }
        @{ Name = 'checksums'; Run = {
                Get-ChildItem $Bin -Filter *.exe | Get-FileHash -Algorithm SHA256 | ForEach-Object { "$($_.Hash.ToLower())  $(Split-Path -Leaf $_.Path)" } |
                    Tee-Object (Join-Path $Reports 'SHA256SUMS.txt')
            } }
    )
}
$done = @()
$failed = 0
for ($i = 0; $i -lt $stages.Count; $i++) {
    $s = $stages[$i]
    Write-Host "`n== $($i + 1)/$($stages.Count) $($s.Name)" -ForegroundColor Cyan
    $clock = [Diagnostics.Stopwatch]::StartNew()
    $why = ''
    try { & $s.Run *>&1 | Tee-Object (Join-Path $Reports "ci-$($s.Name -replace ' ', '-').log") | Out-Host } catch { $why = "$_" }
    $done += [ordered]@{ stage = $s.Name; passed = !$why; seconds = [Math]::Round($clock.Elapsed.TotalSeconds, 1); error = $why }
    if ($why) { Write-Host "FAILED: $why" -ForegroundColor Red; $failed = $i + 1; break }
}
$skipped = @($stages | Select-Object -Skip $done.Count | ForEach-Object { $_.Name })
[ordered]@{ version = $Version; when = (Get-Date).ToString('s'); quick = [bool]$Quick; passed = !$failed; stages = $done; notRun = $skipped } |
    ConvertTo-Json -Depth 4 | Set-Content (Join-Path $Reports 'ci.json')
Write-Host ''
foreach ($d in $done) { Write-Host ('{0,-18} {1,-6} {2,6} s' -f $d.stage, $(if ($d.passed) { 'passed' } else { 'FAILED' }), $d.seconds) }
foreach ($n in $skipped) { Write-Host ('{0,-18} not run' -f $n) }
Write-Host 'Not available: a Blood formatter (only whitespace is checked).'
exit $failed
