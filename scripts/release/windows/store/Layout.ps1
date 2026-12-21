#requires -Version 7.2
# Build resources from the same multi-resolution icon used by Explorer.
function New-RabbitStoreLogos([string]$IconPath, [string]$Destination) {
    Add-Type -AssemblyName System.Drawing.Common
    [void][IO.Directory]::CreateDirectory($Destination)
    $icon = [Drawing.Icon]::new($IconPath, 256, 256)
    try {
        $source = $icon.ToBitmap()
        try {
            $sizes = @{ StoreLogo = 50; Square44x44Logo = 44; Square150x150Logo = 150 }
            foreach ($name in $sizes.Keys) {
                $side = $sizes[$name]
                $bitmap = [Drawing.Bitmap]::new($side, $side)
                try {
                    $g = [Drawing.Graphics]::FromImage($bitmap)
                    try {
                        $g.InterpolationMode = [Drawing.Drawing2D.InterpolationMode]::HighQualityBicubic
                        $g.PixelOffsetMode = [Drawing.Drawing2D.PixelOffsetMode]::HighQuality
                        $g.DrawImage($source, 0, 0, $side, $side)
                    } finally { $g.Dispose() }
                    $bitmap.Save("$Destination/$name.png", [Drawing.Imaging.ImageFormat]::Png)
                } finally { $bitmap.Dispose() }
            }
        } finally { $source.Dispose() }
    } finally { $icon.Dispose() }
}

function New-RabbitStoreManifest([string]$Base, [hashtable]$Product) {
    # Set XML values through the DOM. Partner Center display names can contain
    # ampersands and other characters that must be escaped in the manifest.
    [xml]$xml = Get-Content -LiteralPath "$PSScriptRoot/AppxManifest.xml" -Raw
    $identity = $xml.Package.Identity
    foreach ($key in 'Name', 'Publisher', 'Version', 'ProcessorArchitecture') {
        $identity.SetAttribute($key, $Product[$key])
    }
    $xml.Package.Properties.DisplayName = $Product.DisplayName
    $xml.Package.Properties.PublisherDisplayName = $Product.PublisherDisplayName
    $xml.Package.Applications.Application.VisualElements.SetAttribute('DisplayName', $Product.DisplayName)
    $xml.Save("$Base/AppxManifest.xml")
}

function Assert-RabbitStoreReadback([string]$Base, [string]$Readback) {
    foreach ($file in Get-ChildItem -LiteralPath $Base -File -Force -Recurse) {
        $name = [IO.Path]::GetRelativePath($Base, $file.FullName)
        $actual = Get-FileHash -LiteralPath (Join-Path $Readback $name) -Algorithm SHA256
        if ($actual.Hash -cne (Get-FileHash -LiteralPath $file.FullName -Algorithm SHA256).Hash) {
            throw "MSIX readback mismatch: $name"
        }
    }
    if (Test-Path -LiteralPath "$Readback/AppxSignature.p7x") { throw 'Unexpected signature on the submission package.' }
}
