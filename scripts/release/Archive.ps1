#requires -Version 7.2
# Package already-built binaries on their host OS. Only publish verified archives.
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$Id,
    [Parameter(Mandatory)][string]$Triple,
    [Parameter(Mandatory)][string]$BinDir,
    [string]$FontDir,
    [string]$OutputDirectory,
    [switch]$Offline,
    [switch]$TestInstall
)
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot/Resources.ps1"
$root = Split-Path -Parent (Split-Path -Parent $PSScriptRoot)
$version = (Select-String -LiteralPath "$root/Cargo.toml" -Pattern '^version = "([0-9]+\.[0-9]+\.[0-9]+)"$').Matches[0].Groups[1].Value
$system = $Id.Split('-')[0]
$target = (Get-Content -LiteralPath "$PSScriptRoot/targets.json" -Raw | ConvertFrom-Json) | Where-Object id -eq $Id
if (!$target -or ($target.triple -ne $Triple -and !($system -eq 'windows' -and $Triple -in @(
    $target.triple.Replace('-msvc','-gnu'), $target.triple.Replace('-msvc','-gnullvm')
)))) { throw "Target mismatch: $Id and $Triple" }
if (!$FontDir) { $FontDir = Join-Path $root '.tools/fonts' }
if (!$OutputDirectory) { $OutputDirectory = Join-Path $root "dist/v$version" }
$BinDir = (Resolve-Path -LiteralPath $BinDir).Path
$work = Join-Path $root ('.work/package-' + [Guid]::NewGuid().ToString('N'))
$base = Join-Path $work 'Rabbit'
$resources = $base
$programs = $base
if ($system -eq 'macos') {
    $resources = Join-Path $base 'Rabbit.app/Contents/Resources'
    $programs = Join-Path $base 'Rabbit.app/Contents/MacOS'
}
foreach ($dir in $resources, $programs, "$base/assets", $OutputDirectory) {
    [void][IO.Directory]::CreateDirectory($dir)
}
foreach ($name in 'README.md', 'README.zh-CN.md', 'LICENSE', 'docs', 'licenses') {
    Copy-Item -LiteralPath "$root/$name" -Destination $base -Recurse
}
foreach ($name in 'guide.md', 'screenshots') {
    Copy-Item -LiteralPath "$root/assets/$name" -Destination "$base/assets" -Recurse
}
Copy-Item -LiteralPath "$root/models" -Destination $resources -Recurse
Copy-RabbitFonts $FontDir "$resources/fonts"
& "$PSScriptRoot/../Notices.ps1" -Platform $Triple -OutputPath "$base/licenses/THIRD-PARTY.txt"

if ($system -eq 'windows') {
    Copy-Item -LiteralPath "$BinDir/rabbit.exe" -Destination "$programs/Rabbit.exe"
    Copy-Item -LiteralPath "$BinDir/rabbit-cli.exe" -Destination $programs
} else {
    foreach ($name in 'rabbit', 'rabbit-cli') {
        Copy-Item -LiteralPath "$BinDir/$name" -Destination $programs
        & chmod 755 "$programs/$name"
        if ($LASTEXITCODE) { throw "Could not set executable bit for $name" }
    }
    $icon = Join-Path $work 'Rabbit.png'
    & "$BinDir/examples/build_icon" $icon
    if ($LASTEXITCODE) { throw 'Icon generation failed.' }
    if ($system -eq 'macos') {
        Copy-RabbitModelNotes "$resources/models" "$base/models"
        # A DMG or PKG installs the application by itself. Carry all notices
        # inside the signed bundle as well as beside it in the portable ZIP.
        # The bundled guides use relative links to the README and quick start.
        foreach ($name in 'docs', 'README.md', 'README.zh-CN.md', 'assets') {
            Copy-Item -LiteralPath "$base/$name" -Destination $resources -Recurse
        }
        Copy-Item -LiteralPath "$base/licenses" -Destination $resources -Recurse
        Copy-Item -LiteralPath "$base/LICENSE" -Destination $resources
        & "$PSScriptRoot/MacBundle.ps1" -App "$base/Rabbit.app" -Version $version -IconPng $icon
    } else {
        Copy-Item -LiteralPath $icon -Destination $base
    }
}

$ext = if ($system -eq 'linux') { 'tar.gz' } else { 'zip' }
$file = "Rabbit-$version-$Id.$ext"
$archive = Join-Path $work $file
switch ($system) {
    'macos' {
        & ditto -c -k --keepParent --norsrc $base $archive
        if ($LASTEXITCODE) { throw 'Creating app ZIP failed' }
    }
    'linux' {
        & tar --sort=name --numeric-owner --owner=0 --group=0 -czf $archive -C $work Rabbit
        if ($LASTEXITCODE) { throw 'Creating tar archive failed' }
    }
    'windows' {
        [IO.Compression.ZipFile]::CreateFromDirectory($base, $archive, [IO.Compression.CompressionLevel]::Optimal, $true, [Text.Encoding]::UTF8)
    }
}
& "$PSScriptRoot/VerifyArchive.ps1" -Archive $archive -Id $Id -Triple $Triple -Version $version
. "$PSScriptRoot/Artifact.ps1"
& "$PSScriptRoot/Installers.ps1" -Id $Id -Base $base -Version $version -BinDir $BinDir -OutputDirectory $OutputDirectory -Offline:$Offline -TestInstall:$TestInstall
Publish-RabbitArtifact $archive $OutputDirectory
