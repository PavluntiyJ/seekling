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
            if ($LASTEXITCODE -ne 0) { throw 'Could not check tracked files.' }
            if ($bad) { throw "Found $($bad.Count) tracked index, settings or output file(s). Check git ls-files locally." }
            # On a push to main, origin/main already points to HEAD. Check all available history.
            # Use NUL between fields (names can contain pipes) and keep personal details out of logs.
            $commits = @(& git -C $Root log HEAD --format='%h%x00%an%x00%ae%x00%cn%x00%ce')
            if ($LASTEXITCODE -ne 0 -or !$commits.Count) { throw 'Could not check commit identities.' }
            $ownerBad = @()
            $extWarn = @()
            $allowedEmail = '(@users\.noreply\.github\.com$|@noreply\.anthropic\.com$|^renovate\[bot\]@|^github-actions\[bot\]@|^dependabot\[bot\]@)'
            foreach ($line in $commits) {
                $parts = $line -split '\x00'
                if ($parts.Count -ne 5) { throw 'Could not parse a commit identity.' }
                $sha, $an, $ae, $cn, $ce = $parts
                foreach ($pair in @(@($an, $ae), @($cn, $ce))) {
                    $who, $mail = $pair[0], $pair[1]
                    if ($who -eq 'PavluntiyJ') {
                        if ($mail -cne 'PavluntiyJ@users.noreply.github.com') { $ownerBad += $sha }
                    } elseif ($mail -and $mail -notmatch $allowedEmail) { $extWarn += $sha }
                }
            }
            if ($extWarn) { Write-Warning "External contributor email needs review in: $(($extWarn | Sort-Object -Unique) -join ', ')" }
            if ($ownerBad) { throw "Owner must use the GitHub noreply address in: $(($ownerBad | Sort-Object -Unique) -join ', ')" }
            "Checked tracked files and $($commits.Count) commit identities."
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
