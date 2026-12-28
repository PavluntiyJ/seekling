<#
.SYNOPSIS
Downloads the pinned Blood and LLVM into .toolchain, and the libraries in package.lock into Blood's cache. Nothing is installed.
.PARAMETER Hooks
Also makes this repository run scripts\ci.ps1 -Quick before each commit.
.PARAMETER NoLibraries
Leaves the libraries out. For update-toolchain.ps1, which has a new Blood before package.lock fits it.
#>
param([switch]$Hooks, [ValidateSet('all', 'blood', 'llvm')][string]$Only = 'all', [switch]$NoLibraries)
. "$PSScriptRoot\common.ps1"

# Paths are taken literally everywhere: the repository may be in a folder with [brackets] in its name.
$dl = Join-Path $Tools 'dl'
[void][IO.Directory]::CreateDirectory($dl)
$selected = if ($Only -eq 'all') { $Pins } else { @($Pins | Where-Object Name -eq $Only) }
foreach ($p in $selected) {
    $dir = Join-Path $Tools $p.Dir
    if (Test-Path -LiteralPath (Join-Path $dir $p.Probe)) { "$($p.Name) $($p.Version) is ready"; continue }
    $file = Join-Path $dl $p.File
    if (-not (Test-Path -LiteralPath $file)) {
        "Downloading $($p.Url)"
        Invoke-WebRequest $p.Url -OutFile "$file.part"
        Move-Item -LiteralPath "$file.part" -Destination $file
    }
    $hash = (Get-FileHash -LiteralPath $file -Algorithm SHA256).Hash.ToLower()
    if ($hash -ne $p.Sha256) { throw "$file has SHA-256 $hash, expected $($p.Sha256). Delete it and try again." }
    $tmp = "$dir.part"
    if (Test-Path -LiteralPath $tmp) { Remove-Item -LiteralPath $tmp -Recurse -Force }
    [void][IO.Directory]::CreateDirectory($tmp)
    if ($p.File -like '*.zip') {
        # Not Expand-Archive: it fails in a folder with brackets in its name, even with -LiteralPath.
        Add-Type -AssemblyName System.IO.Compression.FileSystem
        [IO.Compression.ZipFile]::ExtractToDirectory($file, $tmp)
    } else {
        # Windows' own tar can't open this archive: its window is larger than tar allows. Node can.
        if (-not (Get-Command node -ErrorAction SilentlyContinue)) { throw 'Unpacking LLVM needs Node 22.15 or later on PATH.' }
        $tar = $file -replace '\.zst$', ''
        & node -e "const z=require('zlib'),f=require('fs');require('stream').pipeline(f.createReadStream(process.argv[1]),z.createZstdDecompress({params:{[z.constants.ZSTD_d_windowLogMax]:31}}),f.createWriteStream(process.argv[2]),e=>{if(e){console.error(e.message);process.exit(1)}})" $file $tar
        if ($LASTEXITCODE -ne 0) { throw 'Could not decompress LLVM.' }
        # Windows' tar garbles letters outside the ANSI code page in its arguments, so it is started inside
        # the target folder and given only a relative ASCII name.
        Push-Location -LiteralPath $tmp
        try {
            & "$env:SystemRoot\System32\tar.exe" -xf "..\dl\$(Split-Path -Leaf $tar)"
            if ($LASTEXITCODE -ne 0) { throw 'Could not unpack LLVM.' }
        } finally { Pop-Location }
        Remove-Item -LiteralPath $tar
    }
    # Both archives may hold one top folder; keep what is inside it.
    $from = $tmp
    if (-not (Test-Path -LiteralPath (Join-Path $from $p.Probe))) { $from = (Get-ChildItem -LiteralPath $tmp -Directory | Select-Object -First 1).FullName }
    if (-not (Test-Path -LiteralPath (Join-Path $from $p.Probe))) { throw "$($p.File) does not hold $($p.Probe)" }
    Move-Item -LiteralPath $from -Destination $dir
    if (Test-Path -LiteralPath $tmp) { Remove-Item -LiteralPath $tmp -Recurse -Force }
    "$($p.Name) $($p.Version) unpacked"
}
if ($Only -eq 'all') { Assert-Toolchain }
# The libraries in package.lock, with the hashes it has. Nothing after this needs the network.
if (-not $NoLibraries -and (Test-Path -LiteralPath (Join-Path $Tools "$($Pins[0].Dir)\$($Pins[0].Probe)"))) { Invoke-Tool blood @('pkg', 'fetch') }
if ($Hooks) {
    & git -C $Root config core.hooksPath scripts/hooks
    'Commits in this repository now run scripts\ci.ps1 -Quick first'
}
