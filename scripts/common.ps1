# Shared by every script. Nothing here changes the machine outside this folder.
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
$Root = Split-Path $PSScriptRoot
$Tools = Join-Path $Root '.toolchain'
$Reports = Join-Path $Root 'reports'
$Bin = Join-Path $Root 'build\bin'

# Pinned downloads. bootstrap.ps1 refuses anything with another hash.
$Pins = @(
    @{
        Name = 'blood'; Version = '0.0.25'; Dir = 'blood-0.0.25'; Probe = 'bin\blood.exe'
        Url = 'https://github.com/anomalyco/blood/releases/download/v0.0.25/blood-0.0.25-windows-x86_64.zip'
        File = 'blood-0.0.25-windows-x86_64.zip'
        Sha256 = '5a1b0c39c73243f5371d05e60f9f9880255f1d8e3b5069a86c4c77f4bf81b914'
    }
    @{
        Name = 'llvm'; Version = '23.1.7'; Dir = 'llvm-23.1.7'; Probe = 'bin\clang.exe'
        Url = 'https://github.com/llvm/llvm-project/releases/download/llvmorg-23.1.7/clang%2Bllvm-23.1.7-x86_64-pc-windows-msvc.tar.zst'
        File = 'clang+llvm-23.1.7-x86_64-pc-windows-msvc.tar.zst'
        Sha256 = '525654af41500b4ead89a02f1657d23fc1351ffb3950a936155fd19bf77c5322'
    }
)

$env:PATH = "$Tools\$($Pins[0].Dir)\bin;$Tools\llvm-23.1.7\bin;$env:PATH"
$env:BLOOD_CC = ("$Tools\llvm-23.1.7\bin\clang.exe" -replace '\\', '/')
$Version = (Get-Content -Raw (Join-Path $Root 'VERSION')).Trim()

# Runs a program with stdin closed, shows its output, and throws if it fails.
function Invoke-Tool([string]$Exe, [string[]]$Arguments) {
    Push-Location $Root
    try {
        $null | & $Exe @Arguments 2>&1 | ForEach-Object { "$_" } | Where-Object { $_ -notmatch 'unprepared|same as above' } | Out-Host
        if ($LASTEXITCODE -ne 0) { throw "$Exe $($Arguments -join ' ') failed with exit code $LASTEXITCODE" }
    } finally { Pop-Location }
}

function Assert-Toolchain {
    foreach ($p in $Pins) {
        if (-not (Test-Path (Join-Path $Tools "$($p.Dir)\$($p.Probe)"))) { throw "$($p.Name) $($p.Version) is missing. Run scripts\bootstrap.ps1." }
    }
    $found = "$($null | & blood -V 2>&1)"
    if ($found -notmatch [regex]::Escape($Pins[0].Version)) { throw "Expected Blood $($Pins[0].Version), found: $found" }
    $found = "$(& clang --version | Select-Object -First 1)"
    if ($found -notmatch [regex]::Escape($Pins[1].Version)) { throw "Expected LLVM $($Pins[1].Version), found: $found" }
}
