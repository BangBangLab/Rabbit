#requires -Version 7.2
[CmdletBinding()]
param([switch]$Offline, [switch]$SkipChecks)
$ErrorActionPreference='Stop'
$root=Split-Path -Parent $PSScriptRoot
Push-Location -LiteralPath $root
try {
    if (Test-Path -LiteralPath '.tools/cargo/bin/cargo.exe') {
        $env:CARGO_HOME = Join-Path $root '.tools/cargo'
        $env:RUSTUP_HOME = Join-Path $root '.tools/rustup'
        $env:Path = "$env:CARGO_HOME\bin;$env:Path"
    }
    $hostInfo=(& rustc -vV | Select-String '^host: (.+)$').Matches.Groups[1].Value
    if ($hostInfo -notlike 'x86_64-pc-windows-*') { throw 'Run this packaging script on Windows x64.' }
    . "$PSScriptRoot/release/Resources.ps1"
    $env:RABBIT_FONT_DIR = Join-Path $root '.tools/fonts'
    Initialize-RabbitFonts $env:RABBIT_FONT_DIR -Offline:$Offline
    $argsList=@('--locked')
    if ($Offline) {$argsList+='--offline'}
    if (!$SkipChecks) {
        & cargo fmt --all -- --check
        if ($LASTEXITCODE) {throw 'Formatting check failed'}
        & cargo clippy @argsList --all-targets -- -D warnings
        if ($LASTEXITCODE) {throw 'Clippy failed'}
        & cargo test @argsList --release --all-targets
        if ($LASTEXITCODE) {throw 'Release tests failed'}
    }
    & cargo build @argsList --release --bins
    if ($LASTEXITCODE) {throw 'Build failed'}
    & "$PSScriptRoot/Notices.ps1" -Platform $hostInfo

    Assert-RabbitHashes "$root/models/small" $modelHashes
    $dist=Join-Path $root 'dist'
    $install=Join-Path $dist 'Rabbit'
    [void][IO.Directory]::CreateDirectory($install)
    function Get-RabbitFiles([string[]]$paths) {
        foreach ($path in $paths) {
            Get-ChildItem -LiteralPath $path -File -Recurse -Force | Sort-Object FullName | ForEach-Object {
                if ($_.Attributes -band [IO.FileAttributes]::ReparsePoint) {throw "Unexpected link $_"}
                [IO.Path]::GetRelativePath($root,$_.FullName).Replace('\','/')
            }
        }
    }
    function New-RabbitArchive([string]$name,[string]$base,[string]$prefix,[string[]]$entries) {
        $file=Join-Path $dist $name
        $tmp=Join-Path $dist ([Guid]::NewGuid().ToString()+'.tmp')
        $zip=[IO.Compression.ZipFile]::Open($tmp,[IO.Compression.ZipArchiveMode]::Create)
        try {
            foreach($path in $entries) {
                [void][IO.Compression.ZipFileExtensions]::CreateEntryFromFile($zip,(Join-Path $base $path),"$prefix/$path",[IO.Compression.CompressionLevel]::Optimal)
            }
        } finally {$zip.Dispose()}
        [IO.File]::Move($tmp,$file,$true)
        "$((Get-FileHash -LiteralPath $file -Algorithm SHA256).Hash.ToLowerInvariant())  $name"
    }
    $shared=@(Get-RabbitFiles @('README.md','README.zh-CN.md','LICENSE','docs','models','licenses','assets/guide.md','assets/screenshots'))
    foreach($file in $shared) {
        $to=Join-Path $install $file
        [void][IO.Directory]::CreateDirectory([IO.Path]::GetDirectoryName($to))
        [IO.File]::Copy((Join-Path $root $file),$to,$true)
    }
    Copy-RabbitFonts $env:RABBIT_FONT_DIR "$install/fonts"
    $shared += @($fontHashes.Keys | Sort-Object | ForEach-Object { "fonts/$_" })
    $binaries=@('Rabbit.exe','rabbit-cli.exe')
    foreach ($bin in $binaries) {
        $built=(Resolve-Path -LiteralPath "target/release/$bin").Path
        $to=Join-Path $install $bin
        if (!(Test-Path -LiteralPath $to) -or (Get-FileHash -LiteralPath $built).Hash -ne (Get-FileHash -LiteralPath $to).Hash) {
            [IO.File]::Copy($built,$to,$true)
        }
    }
    $sources=@(Get-RabbitFiles @('Cargo.toml','Cargo.lock','build.rs','.gitignore','.gitattributes','.github','README.md','README.zh-CN.md','README.en.md','LICENSE','src','platform','vendor','examples','tests','assets','models','docs','licenses','scripts'))
    $hashes=@(
        New-RabbitArchive 'Rabbit-Windows-x64.zip' $install 'Rabbit' ($binaries+$shared)
        New-RabbitArchive 'Rabbit-source.zip' $root 'Rabbit' $sources
    )
    $hashes|Set-Content -LiteralPath (Join-Path $dist 'SHA256SUMS.txt') -Encoding ascii
    $hashes
} finally {Pop-Location}
