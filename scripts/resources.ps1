<#
.SYNOPSIS
Puts the icon, manifest and version into a built program. Blood 0.0.23 can't link resources itself.
#>
param([Parameter(Mandatory)][string]$Exe, [Parameter(Mandatory)][string]$Description, [switch]$Window)
. "$PSScriptRoot\common.ps1"
Add-Type -Namespace Sf -Name Res -MemberDefinition @'
[DllImport("kernel32", CharSet = CharSet.Unicode, SetLastError = true)] public static extern IntPtr BeginUpdateResourceW(string file, bool delete);
[DllImport("kernel32", SetLastError = true)] public static extern bool UpdateResourceW(IntPtr h, IntPtr type, IntPtr name, ushort lang, byte[] data, int n);
[DllImport("kernel32", SetLastError = true)] public static extern bool EndUpdateResourceW(IntPtr h, bool discard);
'@

# A VERSIONINFO node: lengths, type, key, padding, value, padding, children.
function Node([string]$Key, [int]$Type, [byte[]]$Value, [byte[][]]$Children) {
    $s = [IO.MemoryStream]::new(); $w = [IO.BinaryWriter]::new($s)
    $pad = { while ($s.Length % 4) { $w.Write([byte]0) } }
    $count = if ($Type) { $Value.Length / 2 } else { $Value.Length }
    $w.Write([uint16]0); $w.Write([uint16]$count); $w.Write([uint16]$Type)
    $w.Write([Text.Encoding]::Unicode.GetBytes("$Key`0")); & $pad
    $w.Write($Value);
    foreach ($c in $Children) { & $pad; $w.Write($c) }
    $b = $s.ToArray()
    [BitConverter]::GetBytes([uint16]$b.Length).CopyTo($b, 0)
    , $b
}
function Text([string]$Key, [string]$Value) { , (Node $Key 1 ([Text.Encoding]::Unicode.GetBytes("$Value`0")) @()) }

$v = @($Version -split '\.') + '0' | ForEach-Object { [uint32]$_ }
$fixed = [IO.MemoryStream]::new(); $w = [IO.BinaryWriter]::new($fixed)
foreach ($x in 0xFEEF04BDL, 0x10000, ($v[0] -shl 16 -bor $v[1]), ($v[2] -shl 16 -bor $v[3]), ($v[0] -shl 16 -bor $v[1]), ($v[2] -shl 16 -bor $v[3]), 0x3F, 0, 0x40004, 1, 0, 0, 0) { $w.Write([uint32]$x) }
$name = Split-Path -Leaf $Exe
$strings = Node '040904b0' 1 @() @((Text 'FileDescription' $Description), (Text 'FileVersion' $Version), (Text 'InternalName' $name), (Text 'OriginalFilename' $name), (Text 'ProductName' 'SwiftFind'), (Text 'ProductVersion' $Version))
$info = Node 'VS_VERSION_INFO' 0 $fixed.ToArray() @((Node 'StringFileInfo' 1 @() @(, $strings)), (Node 'VarFileInfo' 1 @() @(, (Node 'Translation' 0 ([byte[]](9, 4, 0xB0, 4)) @()))))

$h = [Sf.Res]::BeginUpdateResourceW((Resolve-Path $Exe).Path, $false)
if ($h -eq [IntPtr]::Zero) { throw "can't open $Exe for resources" }
function Put([int]$Type, [int]$Id, [byte[]]$Data) { if (-not [Sf.Res]::UpdateResourceW($h, $Type, $Id, 1033, $Data, $Data.Length)) { throw "resource $Type/$Id failed" } }
$ico = [IO.File]::ReadAllBytes((Join-Path $Root 'res\app.ico'))
$n = [BitConverter]::ToUInt16($ico, 4)
$group = [IO.MemoryStream]::new(); $w = [IO.BinaryWriter]::new($group)
$w.Write($ico, 0, 6)
for ($i = 0; $i -lt $n; $i++) {
    $e = 6 + 16 * $i
    $w.Write($ico, $e, 12); $w.Write([uint16]($i + 1))
    $size = [BitConverter]::ToInt32($ico, $e + 8); $at = [BitConverter]::ToInt32($ico, $e + 12)
    Put 3 ($i + 1) ([byte[]]$ico[$at..($at + $size - 1)])
}
Put 14 1 $group.ToArray()
Put 16 1 $info
if ($Window) { Put 24 1 ([IO.File]::ReadAllBytes((Join-Path $Root 'res\app.manifest'))) }
if (-not [Sf.Res]::EndUpdateResourceW($h, $false)) { throw 'writing the resources failed' }
"$name $Version has its icon and version"
