<#
.SYNOPSIS
Builds build\bin\sf.exe and build\bin\Seekling.exe.
.PARAMETER Dev
Builds without optimization, which is quicker.
#>
param([switch]$Dev)
. "$PSScriptRoot\common.ps1"
New-Item -ItemType Directory -Force $Bin | Out-Null
$arguments = @('build', '--locked', '--target-dir', 'target', '-p', 'seekling-cli', '-p', 'seekling-app')
if (-not $Dev) {
    # A panic says where in the source it happened. Without this, that would be a path with the name of whoever built the program.
    $cargo = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { Join-Path $env:USERPROFILE '.cargo' }
    $arguments += '--release', '--config', "target.x86_64-pc-windows-msvc.rustflags=['--remap-path-prefix=$cargo=cargo', '--remap-path-prefix=$Root=seekling']"
}
Invoke-Tool cargo $arguments
foreach ($name in 'sf.exe', 'Seekling.exe') {
    $exe = Join-Path $Bin $name
    Copy-Item -LiteralPath (Join-Path $Root "target\$(if ($Dev) { 'debug' } else { 'release' })\$name") -Destination $exe -Force
    $built = (Get-Item -LiteralPath $exe).VersionInfo.FileVersion
    if ($built -ne $Version) { throw "$name was built as version '$built', expected $Version from VERSION" }

    # DependentLoadFlags, a field of the load configuration: LOAD_LIBRARY_SEARCH_SYSTEM32 for every DLL the
    # program imports. Otherwise a DLL dropped beside it, say in Downloads, would run instead of Windows' own.
    $b = [IO.File]::ReadAllBytes($exe)
    $pe = [BitConverter]::ToInt32($b, 0x3C); $opt = $pe + 24
    if ([BitConverter]::ToUInt32($b, $pe) -ne 0x4550 -or [BitConverter]::ToUInt16($b, $opt) -ne 0x20B) { throw "$name is not a 64-bit program" }
    $rva = [BitConverter]::ToUInt32($b, $opt + 112 + 10 * 8)
    $at = 0
    for ($i = 0; $i -lt [BitConverter]::ToUInt16($b, $pe + 6); $i++) {
        $s = $opt + [BitConverter]::ToUInt16($b, $pe + 20) + 40 * $i
        $from = [BitConverter]::ToUInt32($b, $s + 12)
        if ($rva -ge $from -and $rva -lt $from + [BitConverter]::ToUInt32($b, $s + 16)) { $at = $rva - $from + [BitConverter]::ToUInt32($b, $s + 20) }
    }
    if (-not $rva -or -not $at -or [BitConverter]::ToUInt32($b, $at) -lt 0x50) { throw "$name has no load configuration" }
    if ([BitConverter]::ToUInt16($b, $at + 0x4E) -ne 0x800) { throw "$name would load DLLs from its own folder" }

    $text = [Text.Encoding]::Latin1.GetString($b)
    # No part of Windows. Without it, a program that needs it does not start.
    if ($text -match '(?i)(vcruntime|msvcp)\d+\w*\.dll') { throw "$name needs $($Matches[0])" }
    if (-not $Dev -and $text.Contains($env:USERPROFILE, [StringComparison]::OrdinalIgnoreCase)) { throw "$name holds the path of your user folder" }
    "$name $Version loads DLLs from System32 only and needs none but those of Windows"
}
