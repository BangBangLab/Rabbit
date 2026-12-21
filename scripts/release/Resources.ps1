#requires -Version 7.2
# Pinned, unmodified upstream fonts. No runtime download or system installation.
$fontSource = 'https://raw.githubusercontent.com/notofonts/noto-cjk/f8d157532fbfaeda587e826d4cd5b21a49186f7c/Sans'
$fontHashes = @{
    'LICENSE' = '6a73f9541c2de74158c0e7cf6b0a58ef774f5a780bf191f2d7ec9cc53efe2bf2'
    'NotoSansCJKsc-Regular.otf' = '2c76254f6fc379fddfce0a7e84fb5385bb135d3e399294f6eeb6680d0365b74b'
    'NotoSansCJKsc-Bold.otf' = 'b5f0d1a190a7f9b43c310a8850630af12553df32c4c050543f9059732d9b4c0a'
}
$modelHashes = @{
    'det.onnx' = 'd73e0058b7a8086bbd57f3d10b8bcd4ff95363f67e06e2762b5e814fe9c9410e'
    'rec.onnx' = '5435fd747c9e0efe15a96d0b378d5bd157e9492ed8fd80edf08f30d02fa24634'
    'dict.txt' = 'b5f2bfe2bdd9448429e3e82b51c789775d9b42f2403d082b00662eb77e401c5d'
}

function Assert-RabbitHashes([string]$Directory, [hashtable]$Hashes) {
    foreach ($pair in $Hashes.GetEnumerator()) {
        $file = Join-Path $Directory $pair.Key
        if ((Get-FileHash -LiteralPath $file -Algorithm SHA256).Hash -ne $pair.Value) {
            throw "SHA-256 mismatch: $file"
        }
    }
}

function Assert-RabbitLicense([string]$Directory) {
    $hash = (Get-FileHash -LiteralPath "$PSScriptRoot/../../LICENSE" -Algorithm SHA256).Hash
    Assert-RabbitHashes $Directory @{ 'LICENSE' = $hash }
}

function Initialize-RabbitFonts([string]$Directory, [switch]$Offline) {
    [void][IO.Directory]::CreateDirectory($Directory)
    foreach ($name in $fontHashes.Keys) {
        $file = Join-Path $Directory $name
        if (Test-Path -LiteralPath $file -PathType Leaf) { continue }
        if ($Offline) { throw "Missing font resource in offline mode: $file" }
        $relative = if ($name -eq 'LICENSE') { $name } else { "OTF/SimplifiedChinese/$name" }
        $temp = "$file.$([Guid]::NewGuid()).tmp"
        try {
            Invoke-WebRequest -Uri "$fontSource/$relative" -OutFile $temp -MaximumRetryCount 3 -RetryIntervalSec 4
            if ((Get-FileHash -LiteralPath $temp -Algorithm SHA256).Hash -ne $fontHashes[$name]) {
                throw "Download failed SHA-256 check: $relative"
            }
            [IO.File]::Move($temp, $file)
        } finally {
            if (Test-Path -LiteralPath $temp) { Remove-Item -LiteralPath $temp }
        }
    }
    Assert-RabbitHashes $Directory $fontHashes
}

function Copy-RabbitFonts([string]$From, [string]$To) {
    [void][IO.Directory]::CreateDirectory($To)
    foreach ($name in $fontHashes.Keys) {
        Copy-Item -LiteralPath (Join-Path $From $name) -Destination $To
    }
    Assert-RabbitHashes $To $fontHashes
}

# Portable macOS and Debian have a second guide tree outside the runtime
# resources. Keep README links local without duplicating the model weights.
function Copy-RabbitModelNotes([string]$From, [string]$To) {
    [void][IO.Directory]::CreateDirectory($To)
    foreach ($name in 'README.md', 'LICENSE-APACHE') {
        Copy-Item -LiteralPath (Join-Path $From $name) -Destination $To
    }
}
