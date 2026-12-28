# Shared by every script. Nothing here changes the machine outside this folder.
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
$Root = Split-Path $PSScriptRoot
$Tools = Join-Path $Root '.toolchain'
$Reports = Join-Path $Root 'reports'
$Bin = Join-Path $Root 'build\bin'

# Pinned downloads loaded from scripts\toolchain.json. bootstrap.ps1 refuses anything with another hash.
$ToolchainConfig = Get-Content -Raw -LiteralPath (Join-Path $PSScriptRoot 'toolchain.json') | ConvertFrom-Json
$Pins = @(
    @{
        Name = 'blood'; Version = $ToolchainConfig.blood.version; Dir = $ToolchainConfig.blood.dir; Probe = $ToolchainConfig.blood.probe
        Url = $ToolchainConfig.blood.url; File = $ToolchainConfig.blood.file; Sha256 = $ToolchainConfig.blood.sha256
    }
    @{
        Name = 'llvm'; Version = $ToolchainConfig.llvm.version; Dir = $ToolchainConfig.llvm.dir; Probe = $ToolchainConfig.llvm.probe
        Url = $ToolchainConfig.llvm.url; File = $ToolchainConfig.llvm.file; Sha256 = $ToolchainConfig.llvm.sha256
    }
)

$env:PATH = "$Tools\$($Pins[0].Dir)\bin;$Tools\$($Pins[1].Dir)\bin;$env:PATH"
$env:BLOOD_CC = ("$Tools\$($Pins[1].Dir)\bin\clang.exe" -replace '\\', '/')
# Milliseconds for one test. Blood's own 30 seconds are too short for those that make thousands of folders on GitHub's slow disks.
if (-not $env:BLOOD_TEST_TIMEOUT_MS) { $env:BLOOD_TEST_TIMEOUT_MS = '120000' }
$Version = (Get-Content -Raw -LiteralPath (Join-Path $Root 'VERSION')).Trim()

# Runs a program with stdin closed, shows its output, and throws if it fails.
function Invoke-Tool([string]$Exe, [string[]]$Arguments) {
    Push-Location -LiteralPath $Root
    try {
        $null | & $Exe @Arguments 2>&1 | ForEach-Object { "$_" } | Where-Object { $_ -notmatch 'unprepared|same as above' } | Out-Host
        if ($LASTEXITCODE -ne 0) { throw "$Exe $($Arguments -join ' ') failed with exit code $LASTEXITCODE" }
    } finally { Pop-Location }
}

function Assert-Toolchain {
    foreach ($p in $Pins) {
        if (-not (Test-Path -LiteralPath (Join-Path $Tools "$($p.Dir)\$($p.Probe)"))) { throw "$($p.Name) $($p.Version) is missing. Run scripts\bootstrap.ps1." }
    }
    $found = "$($null | & blood -V 2>&1)"
    if ($found -notmatch [regex]::Escape($Pins[0].Version)) { throw "Expected Blood $($Pins[0].Version), found: $found" }
    $found = "$(& clang --version | Select-Object -First 1)"
    if ($found -notmatch [regex]::Escape($Pins[1].Version)) { throw "Expected LLVM $($Pins[1].Version), found: $found" }
}
