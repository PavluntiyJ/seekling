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
if (-not $SkipChecks) {
    if (& git -C $Root status --porcelain) { throw 'Commit or discard your changes first, so the release matches a commit.' }
    & pwsh -NoProfile -File "$PSScriptRoot\ci.ps1"
    if ($LASTEXITCODE -ne 0) { throw "ci.ps1 failed at stage $LASTEXITCODE" }
}
# Blood links the C runtime dynamically, and this DLL is not part of Windows. Microsoft allows
# shipping it beside a program.
$crt = Get-ChildItem "${env:ProgramFiles(x86)}\Microsoft Visual Studio\2022\*\VC\Redist\MSVC\*\x64\Microsoft.VC143.CRT\vcruntime140.dll", "$env:ProgramFiles\Microsoft Visual Studio\2022\*\VC\Redist\MSVC\*\x64\Microsoft.VC143.CRT\vcruntime140.dll" -ErrorAction SilentlyContinue | Select-Object -Last 1
if (-not $crt) { throw 'vcruntime140.dll was not found. Install the MSVC build tools, which include it.' }
if ((Get-AuthenticodeSignature $crt.FullName).Status -ne 'Valid') { throw "$crt is not signed by Microsoft" }

$name = "SwiftFind-$Version-x64"
$stage = Join-Path $dist $name
if (Test-Path $stage) { Remove-Item -Recurse -Force $stage }
New-Item -ItemType Directory -Force $stage | Out-Null
Copy-Item "$Bin\SwiftFind.exe", "$Bin\sf.exe", $crt.FullName, "$Root\README.md", "$Root\CHANGELOG.md", "$Root\docs\QUERY.md", "$PSScriptRoot\install.ps1", "$PSScriptRoot\uninstall.ps1" $stage
Copy-Item "$Tools\blood-0.0.23\THIRD-PARTY-NOTICES.md" "$stage\THIRD-PARTY-NOTICES.md"
Copy-Item "$Tools\blood-0.0.23\LICENSE" "$stage\BLOOD-LICENSE.txt"
$zip = "$stage.zip"
if (Test-Path $zip) { Remove-Item $zip }
Compress-Archive "$stage\*" $zip
$sums = @(Get-ChildItem $stage -File) + (Get-Item $zip) | Sort-Object Name | ForEach-Object { "$((Get-FileHash $_.FullName -Algorithm SHA256).Hash.ToLower())  $($_.Name)" }
$sums | Set-Content (Join-Path $dist 'SHA256SUMS.txt')
$sums
"`n$zip ($([Math]::Round((Get-Item $zip).Length / 1KB)) KB) from commit $(& git -C $Root rev-parse --short HEAD)"
