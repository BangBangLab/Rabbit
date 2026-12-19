#requires -Version 7.2
# Build the bundle on macOS using Apple's image and signing utilities.
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$App,
    [Parameter(Mandatory)][string]$Version,
    [Parameter(Mandatory)][string]$IconPng
)
$ErrorActionPreference = 'Stop'
if (!$IsMacOS) { throw 'This step requires macOS.' }
$contents = Join-Path $App 'Contents'
$plist = Join-Path $contents 'Info.plist'
$template = Get-Content -LiteralPath "$PSScriptRoot/Info.plist" -Raw
[IO.File]::WriteAllText($plist, $template.Replace('RABBIT_VERSION', $Version))
& plutil -lint $plist
if ($LASTEXITCODE) { throw 'Invalid bundle metadata' }

$icons = Join-Path (Split-Path -Parent $IconPng) 'Rabbit.iconset'
[void][IO.Directory]::CreateDirectory($icons)
foreach ($side in 16, 32, 128, 256, 512) {
    foreach ($scale in 1, 2) {
        $pixels = $side * $scale
        $suffix = if ($scale -eq 1) { '' } else { '@2x' }
        $file = Join-Path $icons "icon_${side}x$side$suffix.png"
        & sips -z $pixels $pixels $IconPng --out $file | Out-Null
        if ($LASTEXITCODE) { throw "Could not create $file" }
    }
}
& iconutil -c icns $icons -o "$contents/Resources/Rabbit.icns"
if ($LASTEXITCODE) { throw 'Could not create Rabbit.icns' }

# Ad hoc only. Seal inner code before signing the outer application.
foreach ($item in "$contents/MacOS/rabbit-cli", $App) {
    & codesign --force --sign - --timestamp=none $item
    if ($LASTEXITCODE) { throw "Ad hoc signing failed: $item" }
}
& codesign --verify --deep --strict --verbose $App
if ($LASTEXITCODE) { throw 'Invalid bundle signature' }
