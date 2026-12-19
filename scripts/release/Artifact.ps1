#requires -Version 7.2
function Publish-RabbitArtifact([string]$Path, [string]$Directory) {
    $name = Split-Path -Leaf $Path
    $digest = (Get-FileHash -LiteralPath $Path -Algorithm SHA256).Hash.ToLowerInvariant()
    [void][IO.Directory]::CreateDirectory($Directory)
    $destination = Join-Path $Directory $name
    [IO.File]::Move($Path, $destination, $true)
    [IO.File]::WriteAllText("$destination.sha256", "$digest  $name`n")
    Write-Host "$digest  $name"
}
