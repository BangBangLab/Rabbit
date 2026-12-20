#requires -Version 7.2
# Use the exact staging tree that passed archive readback, including its
# platform-specific third-party notice and both standalone executables.
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$Id,
    [Parameter(Mandatory)][string]$Version,
    [Parameter(Mandatory)][string]$Base,
    [Parameter(Mandatory)][string]$BinDir,
    [Parameter(Mandatory)][string]$OutputDirectory,
    [switch]$Offline,
    [switch]$TestInstall
)
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot/Artifact.ps1"
$system, $arch = $Id.Split('-')
$work = Join-Path (Split-Path -Parent $Base) ('setup-' + [Guid]::NewGuid().ToString('N'))
[void][IO.Directory]::CreateDirectory($work)
$destination = Join-Path $work "Rabbit-$Version-$Id"
switch ($system) {
    'windows' {
        & "$PSScriptRoot/windows/Setup.ps1" -Base $Base -Work $work -Arch $arch -Version $Version -BinDir $BinDir -Destination $destination -Offline:$Offline
        $testArgs = @{ Base = $Base; Arch = $arch; Destination = $destination }
        $outputs = @("$destination.msi", "$destination-setup.exe")
    }
    'macos' {
        & "$PSScriptRoot/macos/Installer.ps1" -Base $Base -Work $work -Version $Version -Destination $destination
        $testArgs = @{ Base = $Base; Package = "$destination.pkg" }
        $outputs = @("$destination.dmg", "$destination.pkg")
    }
    'linux' {
        & "$PSScriptRoot/linux/Deb.ps1" -Base $Base -Work $work -Version $Version -Arch $arch -Destination "$destination.deb"
        $testArgs = @{ Package = "$destination.deb" }
        $outputs = @("$destination.deb")
    }
    default { throw "Unsupported target: $Id" }
}
if ($TestInstall) {
    $test = "$PSScriptRoot/$system/TestInstall.ps1"
    & $test @testArgs -Version $Version -Work $work
    if (!$Offline) {
        $upgrade = Join-Path $work 'upgrade'
        [void][IO.Directory]::CreateDirectory($upgrade)
        $baseline = & "$PSScriptRoot/Baseline.ps1" -Id $Id -Work $upgrade
        & $test @testArgs -Version $Version -Work $upgrade -Baseline $baseline
        Write-Host "Verified $Id upgrade from $($baseline.Version) to $Version and removal."
    }
}
foreach ($path in $outputs) {
    Publish-RabbitArtifact $path $OutputDirectory
}
