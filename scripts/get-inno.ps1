<#
.SYNOPSIS
Installs the compiler for the installer, Inno Setup, on a machine of GitHub's. On your own use winget, as CONTRIBUTING.md says.
#>
. "$PSScriptRoot\common.ps1"
if (-not $env:GITHUB_ACTIONS) { throw 'This is for GitHub Actions. CONTRIBUTING.md says how to install Inno Setup.' }
$url = 'https://github.com/jrsoftware/issrc/releases/download/is-7_1_1/innosetup-7.1.1-x64.exe'
$hash = '8a5a6711c3766a6e5fb74f280ba0e3551e719ce94538d901fdbd1f8f9920b3f0'
$exe = Join-Path $env:RUNNER_TEMP 'innosetup.exe'
Invoke-WebRequest $url -OutFile $exe -MaximumRetryCount 3 -RetryIntervalSec 5
$got = (Get-FileHash -LiteralPath $exe -Algorithm SHA256).Hash
if ($got -ne $hash) { throw "Inno Setup has the hash $got" }
$code = (Start-Process $exe -ArgumentList '/VERYSILENT', '/SUPPRESSMSGBOXES', '/NORESTART', '/CURRENTUSER' -Wait -PassThru).ExitCode
if ($code -ne 0) { throw "Inno Setup did not install: $code" }
