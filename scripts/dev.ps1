<#
.SYNOPSIS
Builds quickly and starts the app with its data in build\data.
#>
. "$PSScriptRoot\common.ps1"
& "$PSScriptRoot\build.ps1" -Dev
& "$Bin\Seekling.exe" --data "$Root\build\data"
