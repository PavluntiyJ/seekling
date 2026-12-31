<#
.SYNOPSIS
Runs every check, then makes dist\Seekling-<version>-x64.zip, the installer and their checksums. Publishes nothing.
.PARAMETER SkipChecks
Packs what is already built. For trying the script out, not for a release.
#>
param([switch]$SkipChecks)
. "$PSScriptRoot\common.ps1"
$dist = Join-Path $Root 'dist'
if (-not $SkipChecks) {
    if (& git -C $Root status --porcelain) { throw 'Commit or discard your changes first, so the release matches a commit.' }
    & pwsh -NoProfile -File "$PSScriptRoot\ci.ps1"
    if ($LASTEXITCODE -ne 0) { throw "ci.ps1 failed at stage $LASTEXITCODE" }
}
foreach ($exe in 'Seekling.exe', 'sf.exe') {
    $built = (Get-Item -LiteralPath "$Bin\$exe").VersionInfo.FileVersion
    if ($built -ne $Version) { throw "build\bin\$exe is version '$built' and not $Version. Run scripts\build.ps1." }
}
$name = "Seekling-$Version-x64"
$stage = Join-Path $dist $name
if (Test-Path $stage) { Remove-Item -Recurse -Force $stage }
New-Item -ItemType Directory -Force $stage | Out-Null
Copy-Item "$Bin\Seekling.exe", "$Bin\sf.exe", "$Root\CHANGELOG.md", "$Root\docs\QUERY.md", "$Root\THIRD-PARTY-NOTICES.md", "$PSScriptRoot\install.ps1", "$PSScriptRoot\uninstall.ps1" $stage
# The ZIP and per-user install keep the guides together and omit the GitHub banner.
$readme = Get-Content -Raw -LiteralPath "$Root\README.md"
$readme = $readme -replace '^# !\[.*?\]\(docs/seekling\.svg\)', "# Seekling $Version"
$readme = $readme.Replace('docs/QUERY.md', 'QUERY.md').Replace('](LICENSE)', '](LICENSE.txt)')
foreach ($page in 'PERFORMANCE.md', 'ARCHITECTURE.md', 'ROADMAP.md', 'CONTRIBUTING.md', 'SECURITY.md') {
    $readme = $readme.Replace($page, "https://github.com/PavluntiyJ/seekling/blob/v$Version/$page")
}
Set-Content -LiteralPath "$stage\README.md" -Value $readme -NoNewline
Copy-Item "$Root\LICENSE" "$stage\LICENSE.txt"
$zip = "$stage.zip"
if (Test-Path $zip) { Remove-Item $zip }
Compress-Archive "$stage\*" $zip
$setup = & "$PSScriptRoot\setup.ps1" -Stage $stage -To "$stage-setup.exe"
$sums = @(Get-ChildItem $stage -File) + (Get-Item $zip) + $setup | Sort-Object Name | ForEach-Object { "$((Get-FileHash $_.FullName -Algorithm SHA256).Hash.ToLower())  $($_.Name)" }
# sha256sum on Linux would take a carriage return for a part of the name.
[IO.File]::WriteAllText((Join-Path $dist 'SHA256SUMS.txt'), (($sums -join "`n") + "`n"))
$sums
"`n$zip ($([Math]::Round((Get-Item $zip).Length / 1KB)) KB) and $($setup.Name) ($([Math]::Round($setup.Length / 1KB)) KB) from commit $(& git -C $Root rev-parse --short HEAD)"
