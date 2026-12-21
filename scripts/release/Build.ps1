#requires -Version 7.2
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$Id,
    [switch]$Offline,
    [switch]$TestInstall
)
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot/Resources.ps1"
. "$PSScriptRoot/Environment.ps1"
$root = Split-Path -Parent (Split-Path -Parent $PSScriptRoot)
$target = (Get-Content -LiteralPath "$PSScriptRoot/targets.json" -Raw | ConvertFrom-Json) | Where-Object id -eq $Id
if (!$target) { throw "Unknown target: $Id" }
$triple = $target.triple
$os = if ($IsMacOS) { 'macos' } elseif ($IsLinux) { 'linux' } else { 'windows' }
if (!$Id.StartsWith("$os-")) { throw "Build and test $Id on $($Id.Split('-')[0])." }

Push-Location -LiteralPath $root
try {
    Initialize-RabbitBuild $root $triple -Offline:$Offline
    $argsList = @('--locked', '--offline', '--release', '--target', $triple, '--target-dir', "$root/target")
    # Keep developer machine paths out of shipped artifacts.
    $flags = @("--remap-path-prefix=$root=/rabbit")
    if ($IsWindows) { $flags += "--remap-path-prefix=$($root.Replace('\', '/'))=/rabbit" }
    if ($triple -like '*-windows-msvc') { $flags += '-Ctarget-feature=+crt-static' }
    $env:CARGO_ENCODED_RUSTFLAGS = $flags -join [char]31
    & cargo build @argsList --bins --example build_icon
    if ($LASTEXITCODE) { throw "Build failed: $Id" }

    $env:RABBIT_PREVIEW = Join-Path $root ('.work/screens-' + [Guid]::NewGuid().ToString('N'))
    [void][IO.Directory]::CreateDirectory($env:RABBIT_PREVIEW)
    & cargo test @argsList --all-targets
    if ($LASTEXITCODE) { throw "Tests failed: $Id" }
    $screens = @(Get-ChildItem -LiteralPath $env:RABBIT_PREVIEW -Filter '*.png' -File)
    # Include all eight languages, compact settings and folded code in the release check.
    if ($screens.Count -lt 237 -or ($screens | Where-Object Length -lt 1024)) {
        throw 'Off-screen desktop tests did not produce all expected screenshots.'
    }
    Write-Host "$($screens.Count) off-screen renders passed for $Id"
    & "$PSScriptRoot/Archive.ps1" -Id $Id -Triple $triple -BinDir "$root/target/$triple/release" -Offline:$Offline -TestInstall:$TestInstall
} finally {
    Pop-Location
}
