#requires -Version 7.2
[CmdletBinding()]
param([string]$Selection = 'all')
$ErrorActionPreference = 'Stop'
$targets = Get-Content -LiteralPath "$PSScriptRoot/targets.json" -Raw | ConvertFrom-Json
$chosen = @($targets | Where-Object {
    $Selection -eq 'all' -or $_.id -eq $Selection -or $_.id.Split('-')[0] -eq $Selection
})
if (!$chosen) { throw "Unknown build selection: $Selection" }
if (($targets.id | Sort-Object -Unique).Count -ne $targets.Count) { throw 'Duplicate target ID.' }
@{ include = $chosen } | ConvertTo-Json -Compress -Depth 4
