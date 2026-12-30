<#
.SYNOPSIS
Runs Clippy. Any warning is a failure. The code for Linux is looked at too, if rustup has its target:
rustup target add x86_64-unknown-linux-musl
#>
. "$PSScriptRoot\common.ps1"
Invoke-Tool cargo @('clippy', '--locked', '--all-targets', '--', '-D', 'warnings')
$linux = 'x86_64-unknown-linux-musl'
if ((Get-Command rustup -ErrorAction SilentlyContinue) -and (& rustup target list --installed) -contains $linux) {
    Invoke-Tool cargo @('clippy', '--locked', '--all-targets', '--target', $linux, '--', '-D', 'warnings')
} else { "The code for Linux was not looked at: rustup has no $linux" }
