#requires -Version 7.2
function Publish-RabbitArtifact([string]$Path, [string]$Directory) {
    $name = Split-Path -Leaf $Path
    $digest = (Get-FileHash -LiteralPath $Path -Algorithm SHA256).Hash.ToLowerInvariant()
    [void][IO.Directory]::CreateDirectory($Directory)
    $destination = Join-Path $Directory $name
    # The Windows Installer service can hold a read handle briefly after
    # validation. Copy out, rehash, then atomically publish on the same volume.
    $pending = "$destination.$([Guid]::NewGuid()).tmp"
    [IO.File]::Copy($Path, $pending)
    if ((Get-FileHash -LiteralPath $pending -Algorithm SHA256).Hash -ne $digest) {
        throw "Copy verification failed: $name"
    }
    [IO.File]::Move($pending, $destination, $true)
    [IO.File]::WriteAllText("$destination.sha256", "$digest  $name`n")
    Write-Host "$digest  $name"
}
