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
        if ($TestInstall) {
            & "$PSScriptRoot/windows/TestInstall.ps1" -Base $Base -Work $work -Arch $arch -Version $Version -Destination $destination
        }
        $outputs = @("$destination.msi", "$destination-setup.exe")
    }
    'macos' {
        & "$PSScriptRoot/macos/Installer.ps1" -Base $Base -Work $work -Version $Version -Destination $destination
        if ($TestInstall) {
            & "$PSScriptRoot/macos/TestInstall.ps1" -Base $Base -Work $work -Package "$destination.pkg"
        }
        $outputs = @("$destination.dmg", "$destination.pkg")
    }
    'linux' {
        & "$PSScriptRoot/linux/Deb.ps1" -Base $Base -Work $work -Version $Version -Arch $arch -Destination "$destination.deb"
        if ($TestInstall) {
            & "$PSScriptRoot/linux/TestInstall.ps1" -Package "$destination.deb" -Work $work
        }
        $outputs = @("$destination.deb")
    }
    default { throw "Unsupported target: $Id" }
}
foreach ($path in $outputs) {
    Publish-RabbitArtifact $path $OutputDirectory
}
