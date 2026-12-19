#requires -Version 7.2
# Attach verified files only to an existing draft for this exact commit.
# Never replace files, create tags or publish the release from Actions.
[CmdletBinding()]
param([Parameter(Mandatory)][string]$Directory)
$ErrorActionPreference = 'Stop'
if ($env:DRAFT_ID -notmatch '^[1-9][0-9]+$') { throw 'Expected a numeric draft release ID' }
$version = (Select-String -LiteralPath 'Cargo.toml' -Pattern '^version = "([0-9]+\.[0-9]+\.[0-9]+)"$').Matches[0].Groups[1].Value
$tag = "v$version"
function Get-RabbitDraft {
    $info = & gh api "repos/$env:GITHUB_REPOSITORY/releases/$env:DRAFT_ID" | ConvertFrom-Json
    if ($LASTEXITCODE -or !$info.draft -or $info.tag_name -cne $tag -or $info.target_commitish -cne $env:GITHUB_SHA) {
        throw 'The draft must exist, be unpublished and target the checked-out commit.'
    }
    $info
}
$files = @(Get-ChildItem -LiteralPath $Directory -File)
$manifest = Get-Content -LiteralPath "$Directory/SHA256SUMS.txt"
if ($files.Count -lt 2 -or $files.Count -ne $manifest.Count + 1) { throw 'Unexpected file count' }
foreach ($file in $files) {
    if ($file.Name -eq 'SHA256SUMS.txt') { continue }
    $digest = (Get-FileHash -LiteralPath $file.FullName).Hash.ToLowerInvariant()
    if ("$digest  $($file.Name)" -cnotin $manifest) { throw "Invalid manifest entry: $($file.Name)" }
}
$draft = Get-RabbitDraft
# Address the checked draft by numeric ID. The tag may not exist yet.
$upload = "https://uploads.github.com/repos/$env:GITHUB_REPOSITORY/releases/$env:DRAFT_ID/assets"
$token = ConvertTo-SecureString -String $env:GH_TOKEN -AsPlainText -Force
foreach ($asset in $draft.assets) {
    if ($asset.name -cnotin $files.Name) { throw "Unexpected asset in draft: $($asset.name)" }
}
foreach ($file in $files) {
    $digest = "sha256:$((Get-FileHash -LiteralPath $file.FullName).Hash.ToLowerInvariant())"
    $present = $draft.assets | Where-Object name -CEQ $file.Name
    if (!$present) {
        $uri = $upload + '?name=' + [Uri]::EscapeDataString($file.Name)
        $mime = if ($file.Extension -eq '.txt') { 'text/plain' } else { 'application/octet-stream' }
        $null = Invoke-RestMethod -Uri $uri -Method Post -InFile $file.FullName -ContentType $mime `
            -Authentication Bearer -Token $token -MaximumRedirection 0
        $draft = Get-RabbitDraft
        $present = $draft.assets | Where-Object name -CEQ $file.Name
    }
    if ($present.state -ne 'uploaded' -or $present.digest -cne $digest -or $present.size -ne $file.Length) {
        throw "GitHub asset verification failed: $($file.Name)"
    }
    Write-Host "Verified $($file.Name) $digest"
}
if ($draft.assets.Count -ne $files.Count) { throw 'Unexpected draft asset count' }
Write-Host "Draft $tag is ready for human review. No release published."
