#requires -Version 7.2
[CmdletBinding()]
param([switch]$Offline)
$ErrorActionPreference='Stop'
$root=Split-Path -Parent $PSScriptRoot
$screens=Join-Path $root ('.work/examples-'+[Guid]::NewGuid().ToString('N'))
Push-Location -LiteralPath $root
try {
    if(Test-Path -LiteralPath '.tools/cargo/bin/cargo.exe'){
        $env:CARGO_HOME=Join-Path $root '.tools/cargo'
        $env:RUSTUP_HOME=Join-Path $root '.tools/rustup'
        $env:Path = "$env:CARGO_HOME\bin;$env:Path"
    }
    $build=@('--release','--locked')
    if ($Offline) {$build+='--offline'}
    & "$PSScriptRoot/CheckScreens.ps1" -Offline:$Offline -OutputDirectory $screens
    foreach ($name in @('editor','equations','gallery','batch-files','night','source','table','live-preview','workspace','grid',
                        'split','complete-math','import-pdf','pdf','link','selection','quick','code','language','contents','volumes','review','bundle',
                        'default-editor','remote-choice','remote-preview')) {
        Copy-Item -LiteralPath (Join-Path $screens "$name.png") -Destination 'docs/screenshots/'
    }
    & cargo build @build --bin rabbit-cli
    if ($LASTEXITCODE) {throw 'CLI build failed.'}
    foreach ($extension in @('pdf','docx','html','tex')) {
        & target/release/rabbit-cli.exe convert 'docs/examples/研究笔记.md' "docs/examples/研究笔记.$extension" --force
        if ($LASTEXITCODE) {throw "Example export failed for $extension."}
        & target/release/rabbit-cli.exe convert 'docs/examples/城市里的自然观察.md' "docs/examples/城市里的自然观察.$extension" --force
        if ($LASTEXITCODE) {throw "Contents example export failed for $extension."}
    }
} finally { Pop-Location }
