#requires -Version 7.2
[CmdletBinding()]
param(
    [string]$Platform = 'x86_64-pc-windows-gnu',
    [string]$OutputPath = 'licenses/THIRD-PARTY.txt'
)
$ErrorActionPreference = 'Stop'
$project = Split-Path -Parent $PSScriptRoot
Push-Location -LiteralPath $project
try {
    $packages = & cargo metadata --locked --offline --filter-platform $Platform --format-version 1 | ConvertFrom-Json -AsHashtable -Depth 99
    if ($LASTEXITCODE -ne 0) { throw 'cargo metadata failed' }
    $tree = & cargo tree --locked --offline --target $Platform --edges normal,build --prefix none --format '{p}'
    if ($LASTEXITCODE -ne 0) { throw 'cargo tree failed' }
    $selected = @{}
    foreach ($line in $tree) {
        if ($line -match '^(\S+) v(\S+)') { $selected[$Matches[1] + ' ' + $Matches[2]] = $true }
    }
    $content = [Collections.Generic.List[string]]::new()
    $seen = [Collections.Generic.Dictionary[string,int]]::new([StringComparer]::Ordinal)
    function Register-RabbitLicense([string]$file) {
        $body = ([IO.File]::ReadAllText((Resolve-Path -LiteralPath $file).Path)).Replace("`r`n", "`n").Trim()
        if (!$body -or $body.Contains([char]0)) {throw "Invalid license text $file"}
        if (!$seen.ContainsKey($body)) {
            $content.Add($body)
            $seen[$body] = $content.Count
        }
        $seen[$body]
    }
    $apache = Register-RabbitLicense 'models/LICENSE-APACHE'
    $boost = Register-RabbitLicense 'licenses/BSL-1.0.txt'
    $egui = Register-RabbitLicense 'licenses/egui-MIT.txt'
    $pdf = Register-RabbitLicense 'licenses/pdf-readers-MIT.txt'
    $icons = Register-RabbitLicense 'licenses/Phosphor-Icons.txt'
    $out = [Text.StringBuilder]::new()
    [void]$out.AppendLine("Rabbit Markdown / Third-party notices for $Platform")
    [void]$out.AppendLine('Generated from Cargo.lock and the normal and build dependency graph.')
    [void]$out.AppendLine('Each number in square brackets refers to the full text in the appendix.')
    [void]$out.AppendLine('The licenses below apply to the named components, not the application as a whole.')
    [void]$out.AppendLine("PaddlePaddle PP-OCRv6 detection and recognition models / Apache-2.0 [$apache] / models/README.md")
    [void]$out.AppendLine("Phosphor Icons / MIT [$icons] / https://github.com/phosphor-icons/web")
    [void]$out.AppendLine("Rust standard library / Apache-2.0 [$apache] / https://github.com/rust-lang/rust")
    [void]$out.AppendLine("STIX Two Math and dvipsnames / see latex-rust below and licenses/").AppendLine()
    $count = 0
    $thirdPartyCount = 0
    foreach ($p in ($packages.packages | Sort-Object name,version)) {
        $key = $p.name + ' ' + $p.version
        if (!$selected.ContainsKey($key)) { continue }
        $count++
        if ($p.name -in 'rabbit-markdown', 'rabbit-macos', 'rabbit-windows') { continue }
        $thirdPartyCount++
        $dir = Split-Path -Parent $p.manifest_path
        $files = Get-ChildItem -LiteralPath $dir -Recurse -File | Where-Object {
            $_.Name -match '^(license|licence|copying|copyright|notice|ofl|ufl|unlicense|patents)([._-]|$)' -or
            ($p.name -eq 'epaint_default_fonts' -and $_.Extension -eq '.txt') -or
            $_.Name -eq 'RABBIT.md'
        } | Sort-Object FullName
        $ids = @(
            foreach ($f in $files) {Register-RabbitLicense $f.FullName}
            if ($p.license_file) {Register-RabbitLicense (Join-Path $dir $p.license_file)}
            if ($p.name -in 'adobe-cmap-parser','type1-encoding-parser','pdf-extract') {$pdf}
            if ($p.name -in 'ecolor','eframe','egui','egui-winit','egui_glow','emath','epaint','epaint_default_fonts') {$egui}
            if ($p.name -eq 'clipboard-win') {$boost}
            if ($p.license -eq 'MIT' -and ($p.repository -eq 'https://github.com/madsmtm/objc2' -or $p.name -eq 'dispatch')) {
                Register-RabbitLicense 'licenses/objc2-MIT.txt'
            }
            if ($p.license -like '*Apache-2.0*') {$apache}
        ) | Sort-Object -Unique
        if (!$ids){throw "No license for $key ($($p.license))"}
        [void]$out.AppendLine("$key / $($p.license) [$($ids -join ', ')]")
        if ($p.authors) { [void]$out.AppendLine('  ' + ($p.authors -join ', ')) }
        if ($p.repository) { [void]$out.AppendLine('  ' + $p.repository) }
    }
    if ($count -ne $selected.Count){throw 'Cargo dependency and metadata lists disagree'}
    for ($i=0; $i -lt $content.Count; $i++) {
        [void]$out.AppendLine().AppendLine("======== [$($i+1)] ========").AppendLine().AppendLine($content[$i])
    }
    $destination = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($OutputPath)
    [IO.File]::WriteAllText($destination, $out.ToString(), [Text.UTF8Encoding]::new($false))
    Write-Host "Collected notices for $thirdPartyCount dependencies and additional assets."
}
finally { Pop-Location }
