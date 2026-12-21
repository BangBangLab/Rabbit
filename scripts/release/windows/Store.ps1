#requires -Version 7.2
# Create a separate unsigned Microsoft Store submission. Never publish or
# execute the input archive, install certificates or alter a public release.
[CmdletBinding(DefaultParameterSetName = 'Submit')]
param(
    [Parameter(Mandatory)][string]$Archive,
    [Parameter(Mandatory, ParameterSetName = 'Test')][switch]$TestOnly,
    [Parameter(Mandatory, ParameterSetName = 'Submit')][ValidatePattern('^[a-zA-Z0-9.-]{3,50}$')][string]$IdentityName,
    [Parameter(Mandatory, ParameterSetName = 'Submit')][ValidatePattern('^CN=.+')][string]$Publisher,
    [Parameter(Mandatory, ParameterSetName = 'Submit')][ValidateNotNullOrEmpty()][string]$PublisherDisplayName,
    [Parameter(ParameterSetName = 'Submit')][ValidateNotNullOrEmpty()][string]$DisplayName = 'Rabbit Markdown',
    [string]$MakeAppx,
    [string]$OutputDirectory
)
$ErrorActionPreference = 'Stop'
if (!$IsWindows) { throw 'Run this command on Windows with the Windows SDK installed.' }
. "$PSScriptRoot/store/Layout.ps1"
. "$PSScriptRoot/../Artifact.ps1"
$project = (Resolve-Path -LiteralPath "$PSScriptRoot/../../..").Path
$version = (Select-String -LiteralPath "$project/Cargo.toml" -Pattern '^version = "(\d+\.\d+\.\d+)"$').Matches[0].Groups[1].Value
$source = Get-Item -LiteralPath $Archive
$pattern = '^Rabbit-' + [regex]::Escape($version) + '-windows-(amd64|x86|arm64)\.zip$'
if ($source.PSIsContainer -or $source.Name -cnotmatch $pattern) { throw "Expected the Rabbit $version Windows portable ZIP." }
$arch = $Matches[1]
$target = Get-Content -LiteralPath "$PSScriptRoot/../targets.json" -Raw | ConvertFrom-Json | Where-Object id -eq "windows-$arch"
$manifest = Join-Path $source.DirectoryName 'SHA256SUMS.txt'
$checks = @(Get-Content -LiteralPath $manifest | Where-Object { $_.EndsWith('  ' + $source.Name, [StringComparison]::Ordinal) })
$digest = (Get-FileHash -LiteralPath $source.FullName -Algorithm SHA256).Hash.ToLowerInvariant()
if ($checks.Count -ne 1 -or $checks[0] -cne "$digest  $($source.Name)") { throw 'ZIP failed SHA-256 validation.' }

if (!$MakeAppx) {
    $sdk = Join-Path ${env:ProgramFiles(x86)} 'Windows Kits/10/bin'
    $MakeAppx = Get-ChildItem -Path "$sdk/10.*/x64/makeappx.exe" -File -ErrorAction SilentlyContinue |
        Sort-Object { [version]$_.Directory.Parent.Name } -Descending | Select-Object -First 1 -ExpandProperty FullName
}
if (!$MakeAppx) { throw 'Install the Windows SDK or supply -MakeAppx with its MakeAppx.exe path.' }
$MakeAppx = (Resolve-Path -LiteralPath $MakeAppx).Path
if ($TestOnly) {
    $IdentityName = 'Rabbit.Markdown.PackagingTest'
    $Publisher = 'CN=Rabbit Packaging Test'
    $PublisherDisplayName = 'Rabbit Packaging Test'
    $DisplayName = 'Rabbit Packaging Test'
} elseif (!$IdentityName -or !$Publisher -or !$PublisherDisplayName -or $IdentityName -eq 'Rabbit.Markdown.PackagingTest') {
    throw 'Supply the actual identity from Partner Center.'
}
$product = @{
    Name = $IdentityName; Publisher = $Publisher; PublisherDisplayName = $PublisherDisplayName
    DisplayName = $DisplayName; Version = "$version.0"
    ProcessorArchitecture = @{ amd64 = 'x64'; x86 = 'x86'; arm64 = 'arm64' }[$arch]
}
$parent = [IO.Directory]::CreateDirectory((Join-Path $project '.work'))
if ($parent.Attributes -band [IO.FileAttributes]::ReparsePoint) { throw 'Use a local .work directory.' }
$leaf = 'msix-' + [Guid]::NewGuid().ToString('N')
$work = (New-Item -ItemType Directory -Path (Join-Path $parent.FullName $leaf)).FullName
try {
    $base = Join-Path $work 'Rabbit'
    [IO.Compression.ZipFile]::ExtractToDirectory($source.FullName, $work)
    $triple = $target.triple
    if ($TestOnly) {
        # Local test builds may use the GNU linker. A submission uses MSVC.
        $firstLine = Get-Content -LiteralPath "$base/licenses/THIRD-PARTY.txt" -First 1
        $gnu = $triple.Replace('-msvc','-gnu')
        if ($firstLine -ceq "Rabbit Markdown / Third-party notices for $gnu") { $triple = $gnu }
    }
    & "$PSScriptRoot/../Inspect.ps1" -Base $base -Id $target.id -Triple $triple -Version $version
    if (!$TestOnly -and [version]$version -lt [version]'1.0.4') { throw 'Older Rabbit versions do not support Store-managed updates.' }
    New-RabbitStoreLogos "$project/assets/rabbit.ico" "$base/StoreAssets"
    New-RabbitStoreManifest $base $product
    $suffix = if ($TestOnly) { 'store-test' } else { 'store' }
    $package = Join-Path $work "Rabbit-$version-windows-$arch-$suffix.msix"
    $readback = Join-Path $work 'unpacked'
    & $MakeAppx pack /d $base /p $package /h SHA256
    if ($LASTEXITCODE) { throw 'MakeAppx pack or manifest validation failed.' }
    & $MakeAppx unpack /p $package /d $readback
    if ($LASTEXITCODE) { throw 'MakeAppx unpack failed.' }
    Assert-RabbitStoreReadback $base $readback
    if (!$OutputDirectory) {
        $OutputDirectory = if ($TestOnly) { "$project/.work/store-test" } else { "$project/dist/store/v$version" }
    }
    Publish-RabbitArtifact $package $OutputDirectory
    Write-Host "Verified unsigned $suffix package in $OutputDirectory"
} finally {
    # Only remove our own fresh staging directory, never an input or output tree.
    $staging = Get-Item -LiteralPath $work -Force -ErrorAction SilentlyContinue
    if ($staging -and $staging.Parent.FullName -ceq $parent.FullName -and $staging.Name -ceq $leaf -and
        !($staging.Attributes -band [IO.FileAttributes]::ReparsePoint)) {
        Remove-Item -LiteralPath $staging.FullName -Recurse -Force
    }
}
