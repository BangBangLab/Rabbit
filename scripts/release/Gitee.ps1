#requires -Version 7.2
# Anonymous readback only. Publishing uses the maintainer's Gitee session.
[CmdletBinding()]
param(
    [Parameter(Mandatory)][ValidateSet('Prepare','Verify')][string]$Mode,
    [Parameter(Mandatory)][string]$Release,
    [string]$OutputDirectory,
    [switch]$CompareGitHub
)
$ErrorActionPreference = 'Stop'
$root = Get-Item -LiteralPath $Release
if (!$root.PSIsContainer -or $root.Name -cnotmatch '^v(\d+\.\d+\.\d+)$') { throw 'Expected a dist/vX.Y.Z directory.' }
$version = $Matches[1]
$tag = $root.Name
$targets = Get-Content -LiteralPath "$PSScriptRoot/targets.json" -Raw | ConvertFrom-Json
$manifest = Join-Path $root.FullName 'SHA256SUMS.txt'
$lines = @(Get-Content -LiteralPath $manifest)
if ($lines.Count -ne 22) { throw 'Expected the complete GitHub manifest.' }
$files = foreach ($target in $targets) {
    $ext = switch ($target.id.Split('-')[0]) {
        'windows' { 'msi' }
        'macos'   { 'pkg' }
        'linux'   { 'deb' }
        default   { throw 'Unknown installer type.' }
    }
    "Rabbit-$version-$($target.id).$ext"
}
$files += 'SHA256SUMS.txt'
$local = @{}
foreach ($name in $files) {
    $item = Get-Item -LiteralPath (Join-Path $root.FullName $name)
    if ($item.PSIsContainer -or $item.LinkType -in 'SymbolicLink','Junction' -or $item.Length -le 0 -or $item.Length -gt 100MB) {
        throw "Invalid mirror file: $name"
    }
    $digest = (Get-FileHash -LiteralPath $item.FullName).Hash.ToLowerInvariant()
    if ($name -ne 'SHA256SUMS.txt') {
        $entries = @($lines | Where-Object { $_.EndsWith("  $name", [StringComparison]::Ordinal) })
        if ($entries.Count -ne 1 -or $entries[0] -cne "$digest  $name") { throw "Manifest mismatch: $name" }
    } elseif ($item.Length -gt 64KB) { throw 'Oversized manifest.' }
    $local[$name] = @{ Path = $item.FullName; Size = $item.Length; Hash = $digest }
}
if ($local.Count -ne 9) { throw 'Expected eight unique installers and one manifest.' }

if ($Mode -eq 'Prepare') {
    if (!$OutputDirectory -or $CompareGitHub -or (Test-Path -LiteralPath $OutputDirectory)) {
        throw 'Choose a new -OutputDirectory for Prepare.'
    }
    $folder = New-Item -ItemType Directory -Path $OutputDirectory
    foreach ($name in $files) {
        $path = Join-Path $folder.FullName $name
        [IO.File]::Copy($local[$name].Path, $path, $false)
        if ((Get-FileHash -LiteralPath $path).Hash -ne $local[$name].Hash) { throw "Copy mismatch: $name" }
    }
    Write-Host "Prepared $($files.Count) files for $tag in $($folder.FullName)"
    return
}
if ($OutputDirectory) { throw 'Verify does not write to an output directory.' }

$repo = 'anbang_wang/Rabbit'
$api = "https://gitee.com/api/v5/repos/$repo/releases"
$data = Invoke-RestMethod "$api/latest" -MaximumRedirection 0 -TimeoutSec 30
if ($data.tag_name -cne $tag -or $data.author.id -ne 14728392 -or $data.prerelease -ne $false -or
    "$($data.id)" -cnotmatch '^[1-9]\d*$') { throw "Unexpected Gitee release for $tag" }
$attachments = Invoke-RestMethod "$api/$($data.id)/attach_files?per_page=100" -MaximumRedirection 0 -TimeoutSec 30
if ($CompareGitHub) {
    $github = Invoke-RestMethod "https://api.github.com/repos/BangBangLab/Rabbit-Markdown/releases/tags/$tag" -TimeoutSec 30
    if ($github.tag_name -cne $tag -or $github.draft -or $github.prerelease) { throw 'GitHub release is not public.' }
}
# Do not forward credentials, follow arbitrary links, or run downloaded files.
$handler = [Net.Http.HttpClientHandler]::new()
$handler.AllowAutoRedirect = $false
$handler.UseCookies = $false
$client = [Net.Http.HttpClient]::new($handler)
$client.Timeout = [TimeSpan]::FromMinutes(15)
$client.DefaultRequestHeaders.UserAgent.ParseAdd('Rabbit-Markdown')
try {
    foreach ($name in $files) {
        $url = "https://gitee.com/$repo/releases/download/$tag/$name"
        $allowed = $url, $url.Replace('/Rabbit/','/rabbit/')
        $asset = @($data.assets | Where-Object name -CEQ $name)
        $file = @($attachments | Where-Object name -CEQ $name)
        $expected = $local[$name]
        if ($asset.Count -ne 1 -or $file.Count -ne 1 -or $asset[0].browser_download_url -cnotin $allowed -or
            $file[0].browser_download_url -cnotin $allowed -or $file[0].size -ne $expected.Size) {
            throw "Incorrect Gitee metadata: $name"
        }
        if ($CompareGitHub) {
            $original = @($github.assets | Where-Object name -CEQ $name)
            if ($original.Count -ne 1 -or $original[0].size -ne $expected.Size -or
                $original[0].digest -cne "sha256:$($expected.Hash)") { throw "GitHub mismatch: $name" }
        }
        for ($hop = 0; $hop -le 3; $hop++) {
            $response = $client.GetAsync($url, [Net.Http.HttpCompletionOption]::ResponseHeadersRead).GetAwaiter().GetResult()
            try {
                if ([int]$response.StatusCode -in 301,302,303,307,308) {
                    $location = $response.Headers.Location
                    # The release API keeps the original name. Only the storage
                    # host may normalize the filename to lowercase.
                    $exact = [regex]::Escape($name)
                    $lower = [regex]::Escape($name.ToLowerInvariant())
                    $origin = "gitee\.com/anbang_wang/[Rr]abbit/attach_files/[0-9]+/download/$exact"
                    $cdn = "foruda\.gitee\.com/attach_file/[0-9]+/(?:$exact|$lower)"
                    $pattern = '^https://(?:' + $origin + '|' + $cdn + ')$'
                    if ($hop -eq 3 -or !$location.IsAbsoluteUri -or $location.GetLeftPart('Path') -cnotmatch $pattern -or
                        $location.UserInfo -or $location.Fragment) { throw "Unexpected Gitee redirect: $name" }
                    $url = $location.AbsoluteUri
                    continue
                }
                if ([int]$response.StatusCode -ne 200 -or ($null -ne $response.Content.Headers.ContentLength -and
                    $response.Content.Headers.ContentLength -ne $expected.Size)) { throw "Download failed: $name" }
                $stream = $response.Content.ReadAsStream()
                $timeout = [Threading.CancellationTokenSource]::new($client.Timeout)
                $hash = [Security.Cryptography.IncrementalHash]::CreateHash([Security.Cryptography.HashAlgorithmName]::SHA256)
                try {
                    $buffer = [byte[]]::new(128KB)
                    $length = 0
                    while (($n = $stream.ReadAsync($buffer, 0, $buffer.Length, $timeout.Token).GetAwaiter().GetResult()) -gt 0) {
                        $length += $n
                        if ($length -gt $expected.Size) { throw "Oversized download: $name" }
                        $hash.AppendData($buffer, 0, $n)
                    }
                    if ($length -ne $expected.Size -or [Convert]::ToHexString($hash.GetHashAndReset()) -ne $expected.Hash) {
                        throw "Gitee digest mismatch: $name"
                    }
                } finally { $hash.Dispose(); $timeout.Dispose(); $stream.Dispose() }
                Write-Host "Verified $name $($expected.Hash)"
                break
            } finally { $response.Dispose() }
        }
    }
} finally { $client.Dispose() }
