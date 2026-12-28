<#
.SYNOPSIS
Runs every check, then packs dist\SwiftFind-<version>-x64.zip with its checksums. Publishes nothing.
.PARAMETER SkipChecks
Packs what is already built. For trying the script out, not for a release.
#>
param([switch]$SkipChecks)
. "$PSScriptRoot\common.ps1"
$dist = Join-Path $Root 'dist'
$core = Get-Content -Raw (Join-Path $Root 'src\app\core.blood')
if ($core -notmatch "VERSION: str = `"$([regex]::Escape($Version))`"") { throw 'VERSION and src\app\core.blood disagree' }
foreach ($pkg in 'src\app\package.blood', 'src\cli\package.blood') {
    if ((Get-Content -Raw (Join-Path $Root $pkg)) -notmatch "version: `"$([regex]::Escape($Version))`"") { throw "VERSION and $pkg disagree" }
}
if (-not $SkipChecks) {
    if (& git -C $Root status --porcelain) { throw 'Commit or discard your changes first, so the release matches a commit.' }
    & pwsh -NoProfile -File "$PSScriptRoot\ci.ps1"
    if ($LASTEXITCODE -ne 0) { throw "ci.ps1 failed at stage $LASTEXITCODE" }
}
$name = "SwiftFind-$Version-x64"
$stage = Join-Path $dist $name
if (Test-Path $stage) { Remove-Item -Recurse -Force $stage }
New-Item -ItemType Directory -Force $stage | Out-Null
Copy-Item "$Bin\SwiftFind.exe", "$Bin\sf.exe", "$Root\README.md", "$Root\CHANGELOG.md", "$Root\docs\QUERY.md", "$PSScriptRoot\install.ps1", "$PSScriptRoot\uninstall.ps1" $stage
Copy-Item "$Tools\$($Pins[0].Dir)\THIRD-PARTY-NOTICES.md" "$stage\THIRD-PARTY-NOTICES.md"
Copy-Item "$Tools\$($Pins[0].Dir)\LICENSE" "$stage\BLOOD-LICENSE.txt"
Copy-Item "$Tools\$($Pins[0].Dir)\UNICODE-LICENSE.txt" "$stage\UNICODE-LICENSE.txt"
Copy-Item "$Root\LICENSE" "$stage\LICENSE.txt"
$zip = "$stage.zip"
if (Test-Path $zip) { Remove-Item $zip }
Compress-Archive "$stage\*" $zip
$sums = @(Get-ChildItem $stage -File) + (Get-Item $zip) | Sort-Object Name | ForEach-Object { "$((Get-FileHash $_.FullName -Algorithm SHA256).Hash.ToLower())  $($_.Name)" }
$sums | Set-Content (Join-Path $dist 'SHA256SUMS.txt')
$sums
"`n$zip ($([Math]::Round((Get-Item $zip).Length / 1KB)) KB) from commit $(& git -C $Root rev-parse --short HEAD)"
