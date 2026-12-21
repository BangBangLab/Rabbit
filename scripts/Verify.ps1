#requires -Version 7.2
[CmdletBinding()]
param([string]$Scan,[switch]$CheckSource,[switch]$Offline)
$ErrorActionPreference='Stop'
$root=Split-Path -Parent $PSScriptRoot
$work=Join-Path $root ('.work/verify-'+[Guid]::NewGuid().ToString('N'))
if ($Scan) {$Scan=(Resolve-Path -LiteralPath $Scan).Path}
[void][IO.Directory]::CreateDirectory($work)
Write-Output "Checking packages in $work"
$expected=@('Rabbit-Windows-x64.zip','Rabbit-source.zip')
$names=@{}
foreach($line in Get-Content -LiteralPath (Join-Path $root 'dist/SHA256SUMS.txt')) {
    if ($line -notmatch '^([a-f0-9]{64})  (.+)$' -or $Matches[2] -notin $expected) {throw "Unexpected manifest line $line"}
    $name=$Matches[2]
    $hash=$Matches[1]
    if ($names.ContainsKey($name)) {throw "Duplicate entry $name"}
    $names[$name]=$true
    $path=Join-Path $root "dist/$name"
    if ((Get-FileHash -LiteralPath $path -Algorithm SHA256).Hash -ne $hash) {throw "SHA256 mismatch in $name"}
    $archive=[IO.Compression.ZipFile]::OpenRead($path)
    try {
        $entries=@{}
        foreach ($entry in $archive.Entries) {
            $rel=$entry.FullName
            if ($rel -notmatch '^Rabbit/[^/]' -or $rel -match '(\\|:|(^|/)(\.{1,2}|\.work|\.tools|dist|target|\.git)/)' -or $entries.ContainsKey($rel)) {throw "Invalid path in $name ($rel)"}
            $entries[$rel]=$true
        }
        Write-Output "$name SHA256 OK, $($entries.Count) files"
    } finally {$archive.Dispose()}
    [IO.Compression.ZipFile]::ExtractToDirectory($path,(Join-Path $work $name.Replace('.zip','')))
}
if ($names.Count -ne $expected.Count) {throw 'Incomplete manifest.'}
$base=Join-Path $work 'Rabbit-Windows-x64/Rabbit'
$source=Join-Path $work 'Rabbit-source/Rabbit'
foreach ($dir in @($base,$source)) {
    foreach($file in @('README.md','README.zh-CN.md','LICENSE','assets/screenshots/editor-en.png','docs/开发指南.md','docs/examples/研究笔记.md','docs/examples/城市里的自然观察.md',
                        'docs/screenshots/contents.png','docs/screenshots/editor.png','docs/screenshots/workspace.png',
                        'docs/screenshots/grid.png','docs/screenshots/review.png','docs/screenshots/bundle.png','assets/guide.md','licenses/THIRD-PARTY.txt',
                        'models/small/rec.onnx')) {
        if (!(Test-Path -LiteralPath (Join-Path $dir $file) -PathType Leaf)) {throw "Missing $file"}
    }
}
foreach ($bin in @('Rabbit.exe','rabbit-cli.exe')) {
    if ((Get-FileHash -LiteralPath (Join-Path $base $bin)).Hash -ne (Get-FileHash -LiteralPath (Join-Path $root "target/release/$bin")).Hash) {throw "Stale $bin"}
}
. "$PSScriptRoot/release/Resources.ps1"
Assert-RabbitHashes "$base/fonts" $fontHashes
Assert-RabbitHashes "$base/models/small" $modelHashes
$version = (Select-String -LiteralPath "$source/Cargo.toml" -Pattern '^version = "([^"]+)"$').Matches[0].Groups[1].Value
& "$PSScriptRoot/release/Smoke.ps1" -Cli "$base/rabbit-cli.exe" -Base $base -Work $work -Fixtures "$source/tests/fixtures" -Version $version -Scan $Scan
if ($CheckSource) {
    $params=@('--locked','--target-dir',(Join-Path $root 'target'),'--manifest-path',(Join-Path $source 'Cargo.toml'))
    if ($Offline) {$params+='--offline'}
    & cargo check @params --all-targets
    if ($LASTEXITCODE) {throw 'Source check failed'}
    & cargo check @params --no-default-features --lib --bin rabbit-cli
    if ($LASTEXITCODE) {throw 'Headless library and CLI check failed'}
}
Write-Output 'Package verification passed'
