#requires -Version 7.2
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$Base,
    [Parameter(Mandatory)][string]$Work,
    [Parameter(Mandatory)][string]$Version,
    [Parameter(Mandatory)][string]$Destination
)
$ErrorActionPreference = 'Stop'
if (!$IsMacOS) { throw 'Requires macOS' }
$volume = Join-Path $Work 'volume'
[void][IO.Directory]::CreateDirectory($volume)
& ditto "$Base/Rabbit.app" "$volume/Rabbit.app"
if ($LASTEXITCODE) { throw 'Could not stage the macOS app' }
& ln -s /Applications "$volume/Applications"
if ($LASTEXITCODE) { throw 'Could not create Applications alias' }
& hdiutil create -quiet -fs HFS+ -format UDZO -volname "Rabbit $Version" -srcfolder $volume "$Destination.dmg"
if ($LASTEXITCODE) { throw 'DMG creation failed' }
& hdiutil verify -quiet "$Destination.dmg"
if ($LASTEXITCODE) { throw 'DMG verification failed' }
$mnt = Join-Path $Work 'mounted'
& hdiutil attach -readonly -quiet -noautoopen -nobrowse -mountpoint $mnt "$Destination.dmg"
if ($LASTEXITCODE) { throw 'DMG mount failed' }
try {
    & codesign --verify --deep --strict "$mnt/Rabbit.app"
    if ($LASTEXITCODE) { throw 'Mounted app signature failed' }
    $reported = & "$mnt/Rabbit.app/Contents/MacOS/rabbit-cli" --version
    if ($LASTEXITCODE -or $reported -ne "Rabbit Markdown $Version") { throw 'Mounted CLI failed' }
    if ((Get-Item -LiteralPath "$mnt/Applications").LinkTarget -ne '/Applications') { throw 'No Applications shortcut' }
} finally {
    & hdiutil detach -quiet $mnt
    if ($LASTEXITCODE) { throw 'Could not detach release disk image' }
}

# Install in /Applications, even if another copy exists on the build volume.
$payload = Join-Path $Work 'pkg'
& ditto "$Base/Rabbit.app" "$payload/Rabbit.app"
if ($LASTEXITCODE) { throw 'Could not stage the PKG' }
$components = Join-Path $Work 'components.plist'
& pkgbuild --analyze --root $payload $components
if ($LASTEXITCODE) { throw 'Could not analyze the application' }
& plutil -replace 0.BundleIsRelocatable -bool false $components
if ($LASTEXITCODE) { throw 'Could not disable bundle relocation' }
& pkgbuild --root $payload --component-plist $components --install-location /Applications --identifier com.github.BangBangLab.Rabbit --version $Version "$Destination.pkg"
if ($LASTEXITCODE) { throw 'PKG creation failed' }
& pkgutil --expand-full "$Destination.pkg" "$Work/expanded"
if ($LASTEXITCODE) { throw 'Could not read back the PKG' }
& codesign --verify --strict --deep "$Work/expanded/Payload/Rabbit.app"
if ($LASTEXITCODE) { throw 'PKG app signature failed' }
