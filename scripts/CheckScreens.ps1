#requires -Version 7.2
<#
.SYNOPSIS
    Render the complete off-screen desktop suite to a new folder. Supplying
    -Baseline checks the complete filename set and PNG contents on this host.
#>
[CmdletBinding()]
param([string]$Baseline,[string]$OutputDirectory,[switch]$Offline)
$ErrorActionPreference='Stop'
$root=Split-Path -Parent $PSScriptRoot
if ($Baseline) {
    $Baseline=(Resolve-Path -LiteralPath $Baseline).Path
    $reference=@(Get-ChildItem -LiteralPath $Baseline -File -Filter '*.png')
    if (!$reference) {throw "Baseline contains no .png files: $Baseline"}
}
if (!$OutputDirectory) {$OutputDirectory=Join-Path $root ('.work/screens-'+[Guid]::NewGuid().ToString('N'))}
$dest=$ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($OutputDirectory)
if (Test-Path -LiteralPath $dest) {throw "Choose a new directory to avoid stale screenshots: $dest"}
[void][IO.Directory]::CreateDirectory($dest)
Write-Output "Rendering to $dest"
$old=$env:RABBIT_PREVIEW
Push-Location -LiteralPath $root
try {
    $env:RABBIT_PREVIEW=$dest
    $build=@('--release','--locked','--bin','rabbit')
    if ($Offline) {$build+='--offline'}
    & cargo test @build -- app::render_tests::editor_rendering --exact
    if ($LASTEXITCODE) {throw 'Screenshot rendering failed.'}
    $rendered=@(Get-ChildItem -LiteralPath $dest -File -Filter '*.png')
    if (!$rendered) {throw 'The desktop test produced no images.'}
    Write-Output "$($rendered.Count) screenshots"
    if ($Baseline) {
        $changes=@(
            foreach ($file in $reference) {
                $current=Join-Path $dest $file.Name
                if (!(Test-Path -LiteralPath $current -PathType Leaf)) {
                    "Removed: $($file.Name)"
                } elseif ((Get-FileHash -LiteralPath $current).Hash -ne (Get-FileHash -LiteralPath $file.FullName).Hash) {
                    "Changed: $($file.Name)"
                }
            }
            foreach ($file in $rendered) {
                if ($file.Name -notin $reference.Name) {"Added: $($file.Name)"}
            }
        )
        if ($changes.Count -gt 0) {
            $changes | Write-Output
            throw "$($changes.Count) screenshot differences. Compare $Baseline with $dest"
        }
        Write-Output 'All images match.'
    }
} finally {
    $env:RABBIT_PREVIEW=$old
    Pop-Location
}
