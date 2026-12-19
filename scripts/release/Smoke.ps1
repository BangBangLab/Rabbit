#requires -Version 7.2
# Run the extracted binaries from an unrelated directory without resource overrides.
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$Cli,
    [Parameter(Mandatory)][string]$Base,
    [Parameter(Mandatory)][string]$Fixtures,
    [Parameter(Mandatory)][string]$Work,
    [Parameter(Mandatory)][string]$Version,
    [string]$Scan
)
$ErrorActionPreference = 'Stop'
$oldModelDir = $env:RABBIT_MODEL_DIR
$oldFontDir = $env:RABBIT_FONT_DIR
[void][IO.Directory]::CreateDirectory($Work)
Push-Location -LiteralPath $Work
try {
    $env:RABBIT_MODEL_DIR = $null
    $env:RABBIT_FONT_DIR = $null
    $reported = & $cli --version
    if ($LASTEXITCODE -or $reported -cne "Rabbit Markdown $Version") {
        throw "Incorrect CLI version: $reported (expected Rabbit Markdown $Version)"
    }
    Write-Host $reported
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
} finally {
    $env:RABBIT_MODEL_DIR = $oldModelDir
    $env:RABBIT_FONT_DIR = $oldFontDir
    Pop-Location
}
