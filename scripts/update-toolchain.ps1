<#
.SYNOPSIS
Checks for a newer stable Blood or LLVM release with a Windows x86_64 archive, verifies its SHA-256,
updates scripts\toolchain.json (and workspace.blood, package.lock, version notes for Blood), and runs
verification checks. Works both locally and in GitHub Actions.
.PARAMETER Target
Which toolchain component to update: 'blood' or 'llvm'.
.PARAMETER Version
Optional exact version to pin or roll back to (for example, '0.0.24'). Ignores MinAgeDays when set.
.PARAMETER MinAgeDays
Minimum age in days for a release before picking it automatically (default: 2 for blood, 3 for llvm).
.PARAMETER CheckOnly
Only checks whether a newer eligible release exists; modifies nothing.
.PARAMETER SkipBuild
Updates files and package.lock without running tests and release build.
.PARAMETER ReportDir
Directory to write update-report.json and pr-body.md (defaults to reports\toolchain-update).
#>
param(
    [Parameter(Mandatory)][ValidateSet('blood', 'llvm')][string]$Target,
    [string]$Version = '',
    [int]$MinAgeDays = -1,
    [switch]$CheckOnly,
    [switch]$SkipBuild,
    [string]$ReportDir = ''
)
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
$Root = Split-Path $PSScriptRoot
$Tools = Join-Path $Root '.toolchain'
$ConfigPath = Join-Path $PSScriptRoot 'toolchain.json'
if (-not $ReportDir) { $ReportDir = Join-Path $Root 'reports\toolchain-update' }

if ($MinAgeDays -lt 0) {
    $MinAgeDays = if ($Version) { 0 } elseif ($Target -eq 'blood') { 2 } else { 3 }
}

$cfg = Get-Content -Raw $ConfigPath | ConvertFrom-Json
$cur = $cfg.$Target
$oldVersion = [string]$cur.version
$repo = [string]$cur.repo

$headers = @{ 'User-Agent' = 'Seekling-Toolchain-Updater'; 'Accept' = 'application/vnd.github+json' }
if ($env:GITHUB_TOKEN) { $headers['Authorization'] = "Bearer $($env:GITHUB_TOKEN)" }

function Get-AssetSpec([string]$Name, [string]$Tag) {
    if ($Name -eq 'blood') {
        $ver = $Tag -replace '^v', ''
        return @{
            Version = $ver
            Dir     = "blood-$ver"
            File    = "blood-$ver-windows-x86_64.zip"
            Sums    = 'SHA256SUMS.txt'
        }
    } else {
        $ver = $Tag -replace '^llvmorg-', ''
        return @{
            Version = $ver
            Dir     = "llvm-$ver"
            File    = "clang+llvm-$ver-x86_64-pc-windows-msvc.tar.zst"
            Sums    = ''
        }
    }
}

function Compare-SemVer([string]$A, [string]$B) {
    $pa = @($A -split '\.' | ForEach-Object { [int]$_ })
    $pb = @($B -split '\.' | ForEach-Object { [int]$_ })
    $len = [Math]::Max($pa.Count, $pb.Count)
    for ($i = 0; $i -lt $len; $i++) {
        $va = if ($i -lt $pa.Count) { $pa[$i] } else { 0 }
        $vb = if ($i -lt $pb.Count) { $pb[$i] } else { 0 }
        if ($va -ne $vb) { return $va.CompareTo($vb) }
    }
    0
}

$cutoff = (Get-Date).ToUniversalTime().AddDays(-$MinAgeDays)
$picked = $null

if ($Version) {
    $tag = if ($Target -eq 'blood') { "v$Version" } else { "llvmorg-$Version" }
    $rel = Invoke-RestMethod -Uri "https://api.github.com/repos/$repo/releases/tags/$tag" -Headers $headers
    $spec = Get-AssetSpec $Target $rel.tag_name
    $asset = $rel.assets | Where-Object { $_.name -eq $spec.File } | Select-Object -First 1
    if (-not $asset) { throw "Release $($rel.tag_name) in $repo does not contain asset $($spec.File)" }
    $picked = @{ Release = $rel; Spec = $spec; Asset = $asset }
} else {
    $releases = Invoke-RestMethod -Uri "https://api.github.com/repos/$repo/releases?per_page=30" -Headers $headers
    foreach ($rel in $releases) {
        if ($rel.draft -or $rel.prerelease) { continue }
        $spec = Get-AssetSpec $Target $rel.tag_name
        if ($spec.Version -notmatch '^\d+\.\d+\.\d+$') { continue }
        $pub = if ($rel.published_at -is [DateTime]) {
            $rel.published_at.ToUniversalTime()
        } else {
            [DateTimeOffset]::Parse([string]$rel.published_at, [Globalization.CultureInfo]::InvariantCulture).UtcDateTime
        }
        if ($pub -gt $cutoff) { continue }
        $asset = $rel.assets | Where-Object { $_.name -eq $spec.File } | Select-Object -First 1
        if (-not $asset) { continue }
        if (-not $picked -or (Compare-SemVer $spec.Version $picked.Spec.Version) -gt 0) {
            $picked = @{ Release = $rel; Spec = $spec; Asset = $asset }
        }
    }
}

New-Item -ItemType Directory -Force $ReportDir | Out-Null

if (-not $picked) {
    $rep = [ordered]@{ target = $Target; status = 'no_candidate'; current = $oldVersion; next = $oldVersion; changed = $false }
    $rep | ConvertTo-Json -Depth 4 | Set-Content (Join-Path $ReportDir 'update-report.json')
    "No eligible stable $Target release found (current: $oldVersion, minAgeDays: $MinAgeDays)."
    exit 0
}

$newVersion = $picked.Spec.Version
if (-not $Version -and (Compare-SemVer $newVersion $oldVersion) -le 0) {
    $rep = [ordered]@{ target = $Target; status = 'up_to_date'; current = $oldVersion; next = $newVersion; changed = $false }
    $rep | ConvertTo-Json -Depth 4 | Set-Content (Join-Path $ReportDir 'update-report.json')
    "$Target is already up to date ($oldVersion)."
    exit 0
}
if ($newVersion -eq $oldVersion) {
    $rep = [ordered]@{ target = $Target; status = 'up_to_date'; current = $oldVersion; next = $newVersion; changed = $false }
    $rep | ConvertTo-Json -Depth 4 | Set-Content (Join-Path $ReportDir 'update-report.json')
    "$Target is already at $oldVersion."
    exit 0
}

if ($CheckOnly) {
    $rep = [ordered]@{ target = $Target; status = 'update_available'; current = $oldVersion; next = $newVersion; url = $picked.Asset.browser_download_url; changed = $false }
    $rep | ConvertTo-Json -Depth 4 | Set-Content (Join-Path $ReportDir 'update-report.json')
    "Update available for ${Target}: $oldVersion -> $newVersion"
    exit 0
}

$dlDir = Join-Path $Tools 'dl'
New-Item -ItemType Directory -Force $dlDir | Out-Null
$dlFile = Join-Path $dlDir $picked.Spec.File
if (-not (Test-Path -LiteralPath $dlFile)) {
    "Downloading $($picked.Asset.browser_download_url)"
    Invoke-WebRequest -Uri $picked.Asset.browser_download_url -OutFile "$dlFile.part" -Headers @{ 'User-Agent' = 'Seekling-Toolchain-Updater' }
    Move-Item -LiteralPath "$dlFile.part" -Destination $dlFile -Force
}

$localSha = (Get-FileHash -LiteralPath $dlFile -Algorithm SHA256).Hash.ToLower()
$checks = @("local=$localSha")

# Cross-check against GitHub Release API digest field if published.
if ($picked.Asset.digest) {
    if ($picked.Asset.digest -match '^sha256:([0-9a-fA-F]{64})$') {
        $apiSha = $Matches[1].ToLower()
        if ($apiSha -ne $localSha) {
            throw "SHA-256 mismatch against GitHub API digest for $($picked.Spec.File): local=$localSha api=$apiSha"
        }
        $checks += "github_digest=matched"
    }
}

# Cross-check against release SHA256SUMS.txt if present (Blood publishes it).
if ($picked.Spec.Sums) {
    $sumsAsset = $picked.Release.assets | Where-Object { $_.name -eq $picked.Spec.Sums } | Select-Object -First 1
    if ($sumsAsset) {
        $resp = Invoke-WebRequest -Uri $sumsAsset.browser_download_url -Headers @{ 'User-Agent' = 'Seekling-Toolchain-Updater' }
        $sumsText = if ($resp.Content -is [byte[]]) { [Text.Encoding]::UTF8.GetString($resp.Content) } else { [string]$resp.Content }
        $escaped = [regex]::Escape($picked.Spec.File)
        if ($sumsText -match "(?m)^([0-9a-fA-F]{64})\s+\*?$escaped\s*$") {
            $sumsSha = $Matches[1].ToLower()
            if ($sumsSha -ne $localSha) {
                throw "SHA-256 mismatch against $($picked.Spec.Sums) for $($picked.Spec.File): local=$localSha sums=$sumsSha"
            }
            $checks += "sha256sums=matched"
        } else {
            throw "$($picked.Spec.Sums) did not contain an entry for $($picked.Spec.File)"
        }
    }
}

# 1. Update scripts/toolchain.json
$cfg.$Target.version = $newVersion
$cfg.$Target.dir = $picked.Spec.Dir
$cfg.$Target.file = $picked.Spec.File
$cfg.$Target.url = $picked.Asset.browser_download_url
$cfg.$Target.sha256 = $localSha
($cfg | ConvertTo-Json -Depth 5) + "`n" | ForEach-Object { $_ -replace "`r`n", "`n" } | Set-Content -NoNewline $ConfigPath

# 2. Update Blood workspace + version mentions when updating Blood
if ($Target -eq 'blood') {
    $wsPath = Join-Path $Root 'workspace.blood'
    $ws = [IO.File]::ReadAllText($wsPath) -replace 'toolchain:\s*"[^"]+"', "toolchain: `"$newVersion`""
    [IO.File]::WriteAllText($wsPath, ($ws -replace "`r`n", "`n"))

    $escapedOld = [regex]::Escape($oldVersion)
    foreach ($relPath in 'AGENTS.md', 'SECURITY.md', 'scripts\format.ps1', 'scripts\resources.ps1') {
        $p = Join-Path $Root $relPath
        if (Test-Path -LiteralPath $p) {
            $txt = [IO.File]::ReadAllText($p)
            $upd = $txt -replace "Blood $escapedOld\b", "Blood $newVersion"
            if ($upd -cne $txt) { [IO.File]::WriteAllText($p, ($upd -replace "`r`n", "`n")) }
        }
    }
}

# 3. Bootstrap the newly pinned toolchain
$bootArgs = @(if ($SkipBuild) { '-Only', $Target }) + @(if ($Target -eq 'blood') { '-NoLibraries' })
& pwsh -NoProfile -File (Join-Path $PSScriptRoot 'bootstrap.ps1') @bootArgs
if ($LASTEXITCODE -ne 0) { throw "bootstrap.ps1 failed for $Target $newVersion" }

# 4. Update package.lock via the newly unpacked Blood compiler
$lockLog = @()
$lockOk = $true
if ($Target -eq 'blood') {
    $bloodExe = Join-Path $Tools "$($picked.Spec.Dir)\bin\blood.exe"
    Push-Location $Root
    try {
        $lockLog = @($null | & $bloodExe pkg update 2>&1 | ForEach-Object { "$_" })
        if ($LASTEXITCODE -ne 0) { $lockOk = $false }
    } finally { Pop-Location }
}

# 5. Verify format, lint, tests, and build (capture errors cleanly instead of aborting PR creation)
$steps = @()
$overallOk = $lockOk
if (-not $lockOk) {
    $steps += [ordered]@{ name = 'blood pkg update'; passed = $false; log = ($lockLog -join "`n") }
}

if (-not $SkipBuild -and $lockOk) {
    $plan = @(
        @{ Name = 'format'; Script = 'format.ps1'; Args = @() }
        @{ Name = 'lint'; Script = 'lint.ps1'; Args = @() }
        @{ Name = 'engine tests'; Script = 'test.ps1'; Args = @('-Suite', 'engine') }
        @{ Name = 'native tests'; Script = 'test.ps1'; Args = @('-Suite', 'native') }
        @{ Name = 'app tests'; Script = 'test.ps1'; Args = @('-Suite', 'app') }
        @{ Name = 'release build'; Script = 'build.ps1'; Args = @() }
    )
    foreach ($s in $plan) {
        $out = @(& pwsh -NoProfile -File (Join-Path $PSScriptRoot $s.Script) @($s.Args) 2>&1 | ForEach-Object { "$_" })
        $ok = ($LASTEXITCODE -eq 0)
        $steps += [ordered]@{ name = $s.Name; passed = $ok; log = (($out | Select-Object -Last 80) -join "`n") }
        if (-not $ok) { $overallOk = $false; break }
    }
}

$status = if ($overallOk) { 'ok' } else { 'broken' }
$report = [ordered]@{
    target     = $Target
    status     = $status
    current    = $oldVersion
    next       = $newVersion
    changed    = $true
    releaseUrl = $picked.Release.html_url
    assetUrl   = $picked.Asset.browser_download_url
    sha256     = $localSha
    hashChecks = $checks
    steps      = $steps
}
$report | ConvertTo-Json -Depth 6 | Set-Content (Join-Path $ReportDir 'update-report.json')

$body = [System.Text.StringBuilder]::new()
[void]$body.AppendLine("## Toolchain update: $Target $oldVersion -> $newVersion")
[void]$body.AppendLine()
[void]$body.AppendLine("- **Release**: $($picked.Release.html_url)")
[void]$body.AppendLine("- **Asset**: ``$($picked.Spec.File)``")
[void]$body.AppendLine("- **SHA-256**: ``$localSha`` ($($checks -join ', '))")
[void]$body.AppendLine("- **Status**: $(if ($overallOk) { 'PASSED (local verification green)' } else { 'BROKEN (needs fix before merge)' })")
[void]$body.AppendLine()
[void]$body.AppendLine("> Note: SHA-256 cross-checks verify download integrity against GitHub Release API digest and ``SHA256SUMS.txt`` when published. Both come from the same upstream release publisher, so this guards against transport/mirror tampering, not a compromised upstream release account.")
[void]$body.AppendLine()
if ($steps.Count -gt 0) {
    [void]$body.AppendLine("### Verification summary")
    foreach ($st in $steps) {
        [void]$body.AppendLine("- **$($st.name)**: $(if ($st.passed) { 'passed' } else { 'FAILED' })")
    }
    $failed = $steps | Where-Object { -not $_.passed } | Select-Object -First 1
    if ($failed) {
        [void]$body.AppendLine()
        [void]$body.AppendLine("### Failure log ($($failed.name))")
        [void]$body.AppendLine('```text')
        [void]$body.AppendLine($failed.log)
        [void]$body.AppendLine('```')
        [void]$body.AppendLine()
        [void]$body.AppendLine("### Agent fix brief")
        [void]$body.AppendLine("Check out this PR branch (``chore/toolchain-$Target``), run ``scripts\bootstrap.ps1``, reproduce the failure in ``$($failed.name)`` under $Target $newVersion (check ``blood guide list`` / ``blood show --sig`` for breaking stdlib/syntax changes), apply the minimal fix, add/update tests if semantics changed, verify ``scripts\ci.ps1 -Quick`` and ``scripts\mutants.ps1``, and push the fix commit to this PR branch.")
    }
}
[IO.File]::WriteAllText((Join-Path $ReportDir 'pr-body.md'), ($body.ToString() -replace "`r`n", "`n"))

"Updated ${Target}: $oldVersion -> $newVersion (status: $status)"
if (-not $overallOk) { exit 2 }
