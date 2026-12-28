<#
.SYNOPSIS
Downloads the pinned Blood and LLVM into .toolchain. Nothing is installed.
.PARAMETER Hooks
Also makes this repository run scripts\ci.ps1 -Quick before each commit.
#>
param([switch]$Hooks, [ValidateSet('all', 'blood', 'llvm')][string]$Only = 'all')
. "$PSScriptRoot\common.ps1"

$dl = Join-Path $Tools 'dl'
New-Item -ItemType Directory -Force $dl | Out-Null
$selected = if ($Only -eq 'all') { $Pins } else { @($Pins | Where-Object Name -eq $Only) }
foreach ($p in $selected) {
    $dir = Join-Path $Tools $p.Dir
    if (Test-Path (Join-Path $dir $p.Probe)) { "$($p.Name) $($p.Version) is ready"; continue }
    $file = Join-Path $dl $p.File
    if (-not (Test-Path $file)) {
        "Downloading $($p.Url)"
        Invoke-WebRequest $p.Url -OutFile "$file.part"
        Move-Item "$file.part" $file
    }
    $hash = (Get-FileHash $file -Algorithm SHA256).Hash.ToLower()
    if ($hash -ne $p.Sha256) { throw "$file has SHA-256 $hash, expected $($p.Sha256). Delete it and try again." }
    $tmp = "$dir.part"
    if (Test-Path $tmp) { Remove-Item -Recurse -Force $tmp }
    New-Item -ItemType Directory $tmp | Out-Null
    if ($p.File -like '*.zip') { Expand-Archive $file $tmp } else {
        # Windows' own tar can't open this archive: its window is larger than tar allows. Node can.
        if (-not (Get-Command node -ErrorAction SilentlyContinue)) { throw 'Unpacking LLVM needs Node 22.15 or later on PATH.' }
        $tar = $file -replace '\.zst$', ''
        & node -e "const z=require('zlib'),f=require('fs');require('stream').pipeline(f.createReadStream(process.argv[1]),z.createZstdDecompress({params:{[z.constants.ZSTD_d_windowLogMax]:31}}),f.createWriteStream(process.argv[2]),e=>{if(e){console.error(e.message);process.exit(1)}})" $file $tar
        if ($LASTEXITCODE -ne 0) { throw 'Could not decompress LLVM.' }
        & "$env:SystemRoot\System32\tar.exe" -xf $tar -C $tmp
        if ($LASTEXITCODE -ne 0) { throw 'Could not unpack LLVM.' }
        Remove-Item $tar
    }
    # Both archives may hold one top folder; keep what is inside it.
    $from = $tmp
    if (-not (Test-Path (Join-Path $from $p.Probe))) { $from = (Get-ChildItem $tmp -Directory | Select-Object -First 1).FullName }
    if (-not (Test-Path (Join-Path $from $p.Probe))) { throw "$($p.File) does not hold $($p.Probe)" }
    Move-Item $from $dir
    if (Test-Path $tmp) { Remove-Item -Recurse -Force $tmp }
    "$($p.Name) $($p.Version) unpacked"
}
if ($Only -eq 'all') { Assert-Toolchain }
if ($Hooks) {
    & git -C $Root config core.hooksPath scripts/hooks
    'Commits in this repository now run scripts\ci.ps1 -Quick first'
}
