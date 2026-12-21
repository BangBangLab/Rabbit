#requires -Version 7.2
# Collect only complete, verified packages from one build. Never execute
# downloaded binaries in the job that can write to a draft.
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$Artifacts,
    [Parameter(Mandatory)][string]$Directory
)
$ErrorActionPreference = 'Stop'
$project = Split-Path -Parent (Split-Path -Parent $PSScriptRoot)
$version = (Select-String -LiteralPath "$project/Cargo.toml" -Pattern '^version = "([0-9]+\.[0-9]+\.[0-9]+)"$').Matches[0].Groups[1].Value
$targets = Get-Content -LiteralPath "$PSScriptRoot/targets.json" -Raw | ConvertFrom-Json
if ((Get-ChildItem -LiteralPath $Artifacts -Directory).Count -ne $targets.Count) { throw 'Incomplete set of artifacts' }
if (Test-Path -LiteralPath $Directory) { throw "Choose an empty output location: $Directory" }
[void][IO.Directory]::CreateDirectory($Directory)
$files = [Collections.Generic.List[string]]::new()
foreach ($target in $targets) {
    $id = $target.id
    $prefix = "Rabbit-$version-$id"
    $extensions = switch ($id.Split('-')[0]) {
        'windows' { @('-setup.exe', '.msi', '.zip') }
        'macos' { @('.dmg', '.pkg', '.zip') }
        'linux' { @('.deb', '.tar.gz') }
        default { throw "Invalid target: $id" }
    }
    $package = Join-Path $Artifacts "Rabbit-$id"
    $contents = @(Get-ChildItem -LiteralPath $package -Recurse -Force -File)
    if ($contents.Count -ne 2 * $extensions.Count) { throw "Unexpected files for $id" }
    foreach ($ext in $extensions) {
        $name = "$prefix$ext"
        $source = @($contents | Where-Object Name -CEQ $name)
        if ($source.Count -ne 1 -or $source[0].Length -lt 1MB -or $source[0].Length -gt 1GB) { throw "Invalid $name" }
        $path = $source[0].FullName
        $line = (Get-Content -LiteralPath "$path.sha256" -Raw).Trim()
        $digest = (Get-FileHash -LiteralPath $path).Hash.ToLowerInvariant()
        if ($line -cne "$digest  $name") { throw "Invalid SHA-256 for $name" }
        Copy-Item -LiteralPath $path -Destination $Directory
        $files.Add($name)
    }
    Write-Host "Verified $id"
}
$sourceName = "Rabbit-$version-source.zip"
$prefix = "Rabbit-$version/"
& git -C $project archive --format=zip "--prefix=$prefix" "--output=$Directory/$sourceName" HEAD
if ($LASTEXITCODE) { throw 'Source packaging failed' }
$zip = [IO.Compression.ZipFile]::OpenRead("$Directory/$sourceName")
try {
    foreach ($required in 'Cargo.toml', 'Cargo.lock', 'LICENSE', 'README.md', 'README.zh-CN.md', 'src/main.rs', 'src/lib.rs', 'platform/macos/src/lib.rs',
        'platform/windows/src/lib.rs', 'models/small/rec.onnx', 'assets/rabbit.ico', 'docs/使用指南.md', 'scripts/release/Build.ps1',
        '.github/workflows/packages.yml', 'tests/fixtures/paper.tif', 'vendor/latex-rust/Cargo.toml') {
        if (!$zip.GetEntry("$prefix$required")) { throw "Missing from source: $required" }
    }
} finally {
    $zip.Dispose()
}
$files.Add($sourceName)
$files.Sort([StringComparer]::Ordinal)
# A release should not strand a platform behind a misspelled download link.
$notes = Get-Content -LiteralPath "$project/.github/releases/v$version.md" -Raw
$download = "https://github.com/BangBangLab/Rabbit-Markdown/releases/download/v$version/"
$links = [regex]::Matches($notes, [regex]::Escape($download) + '([\w.\-]+)\)') |
    ForEach-Object { $_.Groups[1].Value } | Sort-Object -Unique
if (!$links -or (Compare-Object -CaseSensitive -ReferenceObject ($files.ToArray() + 'SHA256SUMS.txt') -DifferenceObject $links)) {
    throw 'Release notes do not link to exactly the expected downloads'
}
$sums = foreach ($name in $files) {
    $digest = (Get-FileHash -LiteralPath "$Directory/$name").Hash.ToLowerInvariant()
    "$digest  $name"
}
[IO.File]::WriteAllText("$Directory/SHA256SUMS.txt", ($sums -join "`n") + "`n")
Write-Host "Verified $($files.Count) platform and source files."
