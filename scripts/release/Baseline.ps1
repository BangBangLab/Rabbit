#requires -Version 7.2
# A previous, public installer for upgrade tests on disposable runners.
# Pin the release manifest here, independently of the download server.
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$Id,
    [Parameter(Mandatory)][string]$Work
)
$ErrorActionPreference = 'Stop'
$version = '1.0.5'
$manifestHash = '704bdae8faa9e37852b533181a74794150e123fab1257c7668d14610d3388fa9'
$remote = "https://github.com/BangBangLab/Rabbit-Markdown/releases/download/v$version"
$targets = Get-Content -LiteralPath "$PSScriptRoot/targets.json" -Raw | ConvertFrom-Json
if ($Id -cnotin $targets.id) { throw "Unknown baseline target: $Id" }
$extension = switch ($Id.Split('-')[0]) {
    'windows' { '-setup.exe' } # Exercise the most common EXE to MSI transition.
    'linux' { '.deb' }
    'macos' { '.pkg' }
}
$name = "Rabbit-$version-$Id$extension"
function Get-VerifiedFile([string]$File, [string]$Digest) {
    $path = Join-Path $Work $File
    if (!(Test-Path -LiteralPath $path)) {
        Invoke-WebRequest -Uri "$remote/$File" -OutFile $path -MaximumRetryCount 3
    }
    if ((Get-FileHash -Algorithm SHA256 -LiteralPath $path).Hash -ne $Digest) {
        throw "Invalid baseline digest: $File"
    }
    return $path
}
$manifest = Get-VerifiedFile 'SHA256SUMS.txt' $manifestHash
$pattern = '^([0-9a-f]{64})  ' + [regex]::Escape($name) + '$'
$match = @(Select-String -CaseSensitive -LiteralPath $manifest -Pattern $pattern)
if ($match.Count -ne 1) { throw "Missing baseline installer: $name" }
$package = Get-VerifiedFile $name $match[0].Matches[0].Groups[1].Value
return @{ Package = $package; Version = $version }
