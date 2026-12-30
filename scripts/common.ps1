# Shared by every script. Nothing here changes the machine outside this folder.
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
$Root = Split-Path $PSScriptRoot
$Reports = Join-Path $Root 'reports'
$Bin = Join-Path $Root 'build\bin'
$Version = (Get-Content -Raw -LiteralPath (Join-Path $Root 'VERSION')).Trim()

# Runs a program with stdin closed, shows its output, and throws if it fails.
function Invoke-Tool([string]$Exe, [string[]]$Arguments) {
    if (-not (Get-Command $Exe -ErrorAction SilentlyContinue)) { throw "$Exe is missing. CONTRIBUTING.md says what to install." }
    Push-Location -LiteralPath $Root
    try {
        $null | & $Exe @Arguments 2>&1 | ForEach-Object { "$_" } | Out-Host
        if ($LASTEXITCODE -ne 0) { throw "$Exe $($Arguments -join ' ') failed with exit code $LASTEXITCODE" }
    } finally { Pop-Location }
}
