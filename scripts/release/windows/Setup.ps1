#requires -Version 7.2
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$Base,
    [Parameter(Mandatory)][string]$Work,
    [Parameter(Mandatory)][string]$Arch,
    [Parameter(Mandatory)][string]$Version,
    [Parameter(Mandatory)][string]$BinDir,
    [Parameter(Mandatory)][string]$Destination,
    [switch]$Offline
)
$ErrorActionPreference = 'Stop'
if (!$IsWindows) { throw 'Windows Installer requires Windows.' }
$root = (Resolve-Path -LiteralPath "$PSScriptRoot/../../..").Path
$cache = Join-Path $root '.tools/wix5'
$tool = Join-Path $Work 'tool'
[void][IO.Directory]::CreateDirectory($cache)
$packages = @{
    'wix' = 'f30ef0c74e2a986126539c5780be93ac24e8136eaf723b1937b26272703ae173'
    'wixtoolset.ui.wixext' = '5ef2c707614b9f70b6bbadd2d4abcb4124efee215e9b16bfbc80113079a604c7'
    'wixtoolset.bal.wixext' = '22422b50a925477e33c2b5f78d2965a9a09c6622d17ba5aa5365b20ec662b7c8'
}
foreach ($name in $packages.Keys) {
    $file = "$name.5.0.2.nupkg"
    $path = Join-Path $cache $file
    if (!(Test-Path -LiteralPath $path)) {
        if ($Offline) { throw "WiX package not cached: $file" }
        Invoke-WebRequest "https://api.nuget.org/v3-flatcontainer/$name/5.0.2/$file" -OutFile $path -MaximumRetryCount 3
    }
    if ((Get-FileHash -LiteralPath $path).Hash -ne $packages[$name]) { throw "Bad WiX package: $file" }
    [IO.Compression.ZipFile]::ExtractToDirectory($path, "$tool/$name")
}
$wix = "$tool/wix/tools/net6.0/any/wix.dll"
$ui = "$tool/wixtoolset.ui.wixext/wixext5/WixToolset.UI.wixext.dll"
$bal = "$tool/wixtoolset.bal.wixext/wixext5/WixToolset.BootstrapperApplications.wixext.dll"
$cpu = @{amd64 = 'x64'; x86 = 'x86'; arm64 = 'arm64'}[$Arch]
if (!$cpu) { throw "Unknown Windows architecture: $Arch" }
$msi = "$Destination.msi"
$setup = "$Destination-setup.exe"
$art = Join-Path $Work 'art'
& "$BinDir/examples/build_icon.exe" --installer $art
if ($LASTEXITCODE) { throw 'Windows installer artwork generation failed.' }

# Both entry points use exactly the same MSI, UI, update and uninstall path.
$options = @('-arch', $cpu, '-d', "Icon=$root/assets/rabbit.ico", '-d', "Version=$Version", '-pdbtype', 'none')
& dotnet $wix build @options -ext $ui -culture zh-CN -d "Payload=$Base" -d "Artwork=$art" -o $msi "$PSScriptRoot/Package.wxs"
if ($LASTEXITCODE) { throw 'MSI compilation failed.' }
& dotnet $wix build @options -ext $bal -d "Msi=$msi" -o $setup "$PSScriptRoot/Bundle.wxs"
if ($LASTEXITCODE) { throw 'EXE compilation failed.' }

& dotnet $wix burn extract $setup -o "$Work/readback" -oba "$Work/bootstrapper"
if ($LASTEXITCODE) { throw 'EXE readback failed' }
$inner = @(Get-ChildItem -LiteralPath "$Work/readback" -Recurse -File -Filter '*.msi')
if ($inner.Count -ne 1 -or (Get-FileHash -LiteralPath $inner[0].FullName).Hash -ne (Get-FileHash -LiteralPath $msi).Hash) {
    throw 'Embedded MSI differs from standalone package.'
}
# Isolate MSI COM objects so all database handles close before installation.
& pwsh -NoProfile -File "$PSScriptRoot/CheckMsi.ps1" -Path $msi -Arch $Arch -Version $Version -Base $Base
if ($LASTEXITCODE) { throw 'MSI metadata or UI checks failed' }
