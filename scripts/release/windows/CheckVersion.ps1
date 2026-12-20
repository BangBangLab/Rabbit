#requires -Version 7.2
# Explorer reads the strings. Windows Installer compares the numeric fields.
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$Path,
    [Parameter(Mandatory)][string]$Version
)
$ErrorActionPreference = 'Stop'
$info = [Diagnostics.FileVersionInfo]::GetVersionInfo((Resolve-Path -LiteralPath $Path).Path)
$raw = [version]"$Version.0"
if ($info.ProductVersion -cne $Version -or $info.FileVersion -cne $Version -or
    $info.ProductVersionRaw -ne $raw -or $info.FileVersionRaw -ne $raw) {
    throw "Incorrect Windows version resource: expected $Version, got $($info.ProductVersion) / $($info.FileVersion)"
}
Write-Host "Windows file and product versions verified: $Version ($raw)."
