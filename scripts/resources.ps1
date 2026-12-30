<#
.SYNOPSIS
Replaces a built program's manifest when given, and has Windows load its DLLs from System32 only.
.DESCRIPTION
Blood 0.0.28 embeds the icon, version info and a default manifest from `windows:` in package.blood.
The window needs Common-Controls 6 in its manifest for themed controls, and neither that nor
DependentLoadFlags has a Blood setting, so this finishes both after the link.
#>
param([Parameter(Mandatory)][string]$Exe, [string]$Manifest)
. "$PSScriptRoot\common.ps1"
Add-Type -Namespace Sf -Name Res -MemberDefinition @'
[DllImport("kernel32", CharSet = CharSet.Unicode, SetLastError = true)] public static extern IntPtr BeginUpdateResourceW(string file, bool delete);
[DllImport("kernel32", SetLastError = true)] public static extern bool UpdateResourceW(IntPtr h, IntPtr type, IntPtr name, ushort lang, byte[] data, int n);
[DllImport("kernel32", SetLastError = true)] public static extern bool EndUpdateResourceW(IntPtr h, bool discard);
'@
$name = Split-Path -Leaf $Exe
$path = (Resolve-Path $Exe).Path
$built = (Get-Item $path).VersionInfo.FileVersion
if ($built -ne $Version) { throw "$name was built as version '$built', expected $Version from VERSION" }

if ($Manifest) {
    $data = [IO.File]::ReadAllBytes((Resolve-Path $Manifest).Path)
    $h = [Sf.Res]::BeginUpdateResourceW($path, $false)
    if ($h -eq [IntPtr]::Zero) { throw "can't open $Exe for resources" }
    if (-not [Sf.Res]::UpdateResourceW($h, 24, 1, 1033, $data, $data.Length)) {
        [void][Sf.Res]::EndUpdateResourceW($h, $true)
        throw "manifest resource failed"
    }
    if (-not [Sf.Res]::EndUpdateResourceW($h, $false)) { throw 'writing the manifest failed' }
}

# DependentLoadFlags, a field of the load configuration: LOAD_LIBRARY_SEARCH_SYSTEM32 for every DLL the
# program imports. Otherwise a DLL dropped beside it, say in Downloads, would run instead of Windows' own.
$b = [IO.File]::ReadAllBytes($path)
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
[BitConverter]::GetBytes([uint16]0x800).CopyTo($b, $at + 0x4E)
[IO.File]::WriteAllBytes($path, $b)
"$name $Version has its version from its package and loads DLLs from System32 only"
