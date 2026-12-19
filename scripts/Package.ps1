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

    $modelHashes=@{
        'det.onnx'='d73e0058b7a8086bbd57f3d10b8bcd4ff95363f67e06e2762b5e814fe9c9410e'
        'rec.onnx'='5435fd747c9e0efe15a96d0b378d5bd157e9492ed8fd80edf08f30d02fa24634'
        'dict.txt'='b5f2bfe2bdd9448429e3e82b51c789775d9b42f2403d082b00662eb77e401c5d'
    }
    foreach ($entry in $modelHashes.GetEnumerator()) {
        if ((Get-FileHash -LiteralPath "models/small/$($entry.Key)" -Algorithm SHA256).Hash -ne $entry.Value) {throw "Model hash mismatch: $($entry.Key)"}
    }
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
    $shared=@(Get-RabbitFiles @('README.md','docs','models','licenses','assets/guide.md'))
    foreach($file in $shared) {
        $to=Join-Path $install $file
        [void][IO.Directory]::CreateDirectory([IO.Path]::GetDirectoryName($to))
        [IO.File]::Copy((Join-Path $root $file),$to,$true)
    }
    $binaries=@('Rabbit.exe','rabbit-cli.exe')
    foreach ($bin in $binaries) {
        $built=(Resolve-Path -LiteralPath "target/release/$bin").Path
        $to=Join-Path $install $bin
        if (!(Test-Path -LiteralPath $to) -or (Get-FileHash -LiteralPath $built).Hash -ne (Get-FileHash -LiteralPath $to).Hash) {
            [IO.File]::Copy($built,$to,$true)
        }
    }
    $sources=@(Get-RabbitFiles @('Cargo.toml','Cargo.lock','build.rs','.gitignore','.gitattributes','README.md','src','vendor','examples','tests','assets','models','docs','licenses','scripts'))
    $hashes=@(
        New-RabbitArchive 'Rabbit-Windows-x64.zip' $install 'Rabbit' ($binaries+$shared)
        New-RabbitArchive 'Rabbit-source.zip' $root 'Rabbit' $sources
    )
    $hashes|Set-Content -LiteralPath (Join-Path $dist 'SHA256SUMS.txt') -Encoding ascii
    $hashes
} finally {Pop-Location}
