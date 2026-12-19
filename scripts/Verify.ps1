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
    foreach($file in @('README.md','docs/开发指南.md','docs/examples/研究笔记.md','docs/examples/城市里的自然观察.md',
                        'docs/screenshots/contents.png','docs/screenshots/editor.png','docs/screenshots/workspace.png',
                        'docs/screenshots/grid.png','docs/screenshots/review.png','docs/screenshots/bundle.png','assets/guide.md','licenses/THIRD-PARTY.txt',
                        'models/small/rec.onnx')) {
        if (!(Test-Path -LiteralPath (Join-Path $dir $file) -PathType Leaf)) {throw "Missing $file"}
    }
}
foreach ($bin in @('Rabbit.exe','rabbit-cli.exe')) {
    if ((Get-FileHash -LiteralPath (Join-Path $base $bin)).Hash -ne (Get-FileHash -LiteralPath (Join-Path $root "target/release/$bin")).Hash) {throw "Stale $bin"}
}
$oldModelDir=$env:RABBIT_MODEL_DIR
$env:RABBIT_MODEL_DIR=$null
Push-Location -LiteralPath $work
try {
    $cli=Join-Path $base 'rabbit-cli.exe'
    & $cli --version
    if ($LASTEXITCODE) {throw 'CLI failed'}
    $roundtrip=$null
    foreach ($fmt in @('docx','pdf','html','tex')) {
        & $cli convert (Join-Path $base 'docs/examples/研究笔记.md') "转换 1.$fmt"
        if ($LASTEXITCODE) {throw "Failed writing $fmt"}
        & $cli convert "转换 1.$fmt" "$fmt.md"
        if ($LASTEXITCODE) {throw "Failed reading $fmt"}
        $text=Get-Content -LiteralPath "$fmt.md" -Raw
        foreach ($token in @('读懂公式','\frac','mermaid','0.333325','fn area')) {
            if (!$text.Contains($token)) {throw "Missing $token after $fmt roundtrip"}
        }
        $digest=(Get-FileHash -LiteralPath "$fmt.md" -Algorithm SHA256).Hash
        if ($roundtrip -and $roundtrip -ne $digest) {throw "Roundtrip text differs for $fmt."}
        $roundtrip=$digest
    }
    Write-Output "Identical Markdown after four roundtrips ($roundtrip)"
    $guide=Join-Path $base 'docs/examples/城市里的自然观察'
    $expectedText=[IO.File]::ReadAllText("$guide.md").Replace("`r`n","`n")
    foreach ($fmt in @('docx','pdf','html','tex')) {
        & $cli convert "$guide.$fmt" "目录-$fmt.md"
        if ($LASTEXITCODE) {throw "Failed reading bundled $fmt contents sample"}
        if ([IO.File]::ReadAllText((Join-Path $work "目录-$fmt.md")) -cne $expectedText) {throw "Bundled contents example differs after $fmt."}
    }
    Write-Output 'Bundled table of contents roundtrips OK'
    & $cli split "$guide.md" '自然观察分卷' html --level 2
    if ($LASTEXITCODE) {throw 'Split export failed'}
    $parts=@(Get-ChildItem -LiteralPath '自然观察分卷' -Filter 'part-*.html' -File)
    if ($parts.Count -ne 4) {throw "Unexpected volume count $($parts.Count)"}
    $last=Get-Content -LiteralPath '自然观察分卷/part-00004.html' -Raw
    if (!$last.Contains('part-00002.html#birds') -or !$last.Contains('index.html')) {throw 'Incorrect cross-volume link'}
    Write-Output 'Chapter split and cross-volume links OK'
    $photo=Join-Path $work '配图 1.png'
    Copy-Item -LiteralPath (Join-Path $base 'docs/screenshots/editor.png') -Destination $photo
    $markdown="# 旧城漫步`r`n`r`n![示例][图一]`r`n`r`n[图一]: 配图%201.png`r`n"
    [IO.File]::WriteAllText((Join-Path $work '游记.md'),$markdown)
    & $cli bundle '游记.md' '游记.zip' --strict
    if ($LASTEXITCODE) {throw 'Markdown bundle failed'}
    $unpacked=Join-Path $work '分享文件'
    [IO.Compression.ZipFile]::ExtractToDirectory((Join-Path $work '游记.zip'),$unpacked)
    if ([IO.File]::ReadAllText((Join-Path $unpacked '游记.md')) -cne $markdown) {throw 'Bundle Markdown differs'}
    if ((Get-FileHash -LiteralPath $photo).Hash -ne (Get-FileHash -LiteralPath (Join-Path $unpacked '配图 1.png')).Hash) {throw 'Bundle picture differs'}
    if (@(Get-ChildItem -LiteralPath $unpacked -Recurse -File).Count -ne 2) {throw 'Unexpected bundled files'}
    Write-Output 'ZIP readback, original image hash and CRLF OK'
    & $cli convert '转换 1.pdf' '选取第二页.md' --pages 2 --pdf-mode text
    if ($LASTEXITCODE) { throw 'Page selection failed' }
    $secondPage = Get-Content -LiteralPath '选取第二页.md' -Raw
    if (!$secondPage.Contains('fn area') -or $secondPage.Contains('读懂公式')) { throw 'Unexpected content in PDF selection' }
    Write-Output 'Page selection OK'
    $fixtures=Join-Path $source 'tests/fixtures'
    $samples=@{'cells.xlsx'=@('00008','36.67%','2026-12-19');'items.ods'=@('牛奶','128');'legacy.xls'=@('梨子','33');'paper.tif'=@('123456','987654','第 2 页')}
    foreach($sample in $samples.GetEnumerator()) {
        $target=$sample.Key+'.md'
        & $cli convert (Join-Path $fixtures $sample.Key) $target
        if($LASTEXITCODE){throw "Import failed for $($sample.Key)"}
        $md=Get-Content -LiteralPath $target -Raw
        foreach($part in $sample.Value){if(!$md.Contains($part)){throw "Missing $part in $target"}}
        if($md.Contains('不可公开')){throw 'Hidden sheet was imported'}
    }
    Write-Output 'Spreadsheet and multipage scan imports OK'
    if ($Scan) {
        & $cli convert $Scan 'scan.md'
        if ($LASTEXITCODE) {throw 'Scan failed'}
        $text=Get-Content -LiteralPath 'scan.md' -Raw
        foreach ($token in @('工作记录','123456','Rabbit','rabbit-assets/')) {
            if (!$text.Contains($token)) {throw "Missing $token after OCR"}
        }
        if ($text -notmatch '\((rabbit-assets/[^)]+)\)' -or !(Test-Path -LiteralPath $Matches[1] -PathType Leaf)) {throw 'Missing OCR reference'}
        Write-Output 'Offline recognition OK'
    }
    if ($CheckSource) {
        $params=@('--locked','--target-dir',(Join-Path $root 'target'),'--manifest-path',(Join-Path $source 'Cargo.toml'))
        if ($Offline) {$params+='--offline'}
        & cargo check @params --all-targets
        if ($LASTEXITCODE) {throw 'Source check failed'}
        & cargo check @params --no-default-features --lib --bin rabbit-cli
        if ($LASTEXITCODE) {throw 'Headless library and CLI check failed'}
    }
    Write-Output 'Package verification passed'
} finally {
    $env:RABBIT_MODEL_DIR=$oldModelDir
    Pop-Location
}
