<#
.SYNOPSIS
Writes the Markdown for a GitHub release to standard output. Reads VERSION and CHANGELOG.md.
#>
param([string]$Repository = 'PavluntiyJ/seekling')
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
$version = (Get-Content -Raw -LiteralPath "$root\VERSION").Trim()
if ($version -notmatch '^\d+\.\d+\.\d+$') { throw "Invalid VERSION '$version'" }

$changelog = Get-Content -Raw -LiteralPath "$root\CHANGELOG.md"
$heading = [regex]::Escape($version)
if ($changelog -notmatch "(?ms)^## $heading\r?\n(.*?)(?=^## |\z)") {
    throw "Missing CHANGELOG.md section for $version"
}
$notes = $Matches[1].Trim()
if (!$notes -or $notes -match 'TODO: summarize changes') {
    throw "Finish the CHANGELOG.md section for $version before drafting the release."
}

$base = "https://github.com/$Repository"
$assets = "$base/releases/download/v$version"
$setup = "Seekling-$version-x64-setup.exe"
$zip = "Seekling-$version-x64.zip"
$tar = "Seekling-$version-linux-x64.tar.gz"
@"
**[Windows: $setup]($assets/$setup)** · [Windows without installing: $zip]($assets/$zip) · **[Linux: $tar]($assets/$tar)** · [SHA-256 checksums]($assets/SHA256SUMS.txt) · [Search guide]($base/blob/v$version/docs/QUERY.md)

64-bit Windows 11 on a processor with AVX2, which nearly every Windows 11 PC has. ARM PCs are not supported. The installer needs no administrator rights and updates an installed Seekling, keeping its settings and indexes. Or extract the ZIP and open ``Seekling.exe``; for portable use, create an empty ``portable.txt`` beside the executable before the first launch.

Seekling has no paid code-signing certificate, so Windows SmartScreen may say that it protected your PC. If you downloaded the file from this page, choose **More info**, then **Run anyway**. To check the download first, see the end of these notes.

Linux x64 with AVX2, glibc 2.39 and Qt 6.4 or later. Extract the archive and run ``./install.sh``; it needs no administrator rights.

---

$notes

<details>
<summary>Verify the download in PowerShell</summary>

Run this in the download folder and compare the hash with the line of the same file in [SHA256SUMS.txt]($assets/SHA256SUMS.txt).

~~~powershell
Get-FileHash .\$setup -Algorithm SHA256
~~~

GitHub also signs a record that each file was built from this repository by its release workflow. With the [GitHub CLI](https://cli.github.com) installed and signed in, verify it:

~~~powershell
gh attestation verify .\$setup --repo $Repository
~~~

</details>

<details>
<summary>Verify and unpack on Linux</summary>

With the archive and [SHA256SUMS.txt]($assets/SHA256SUMS.txt) in the same folder:

~~~sh
sha256sum -c --ignore-missing SHA256SUMS.txt
gh attestation verify $tar --repo $Repository
tar -xzf $tar
~~~

The second command needs the [GitHub CLI](https://cli.github.com), signed in, and can be left out.

</details>
"@
