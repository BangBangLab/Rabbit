#requires -Version 7.2
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$Base,
    [Parameter(Mandatory)][string]$Work,
    [Parameter(Mandatory)][string]$Arch,
    [Parameter(Mandatory)][string]$Version,
    [Parameter(Mandatory)][string]$Destination
)
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot/../Resources.ps1"
$debArch = @{x86 = 'i386'; amd64 = 'amd64'; arm64 = 'arm64'}[$Arch]
if (!$IsLinux -or !$debArch) { throw "Invalid Debian build host or architecture: $Arch" }
$root = Join-Path $Work 'deb'
$doc = "$root/usr/share/doc/rabbit-markdown"
$icons = "$root/usr/share/icons/hicolor/scalable/apps"
$apps = "$root/usr/share/applications"
$lib = "$root/usr/lib/rabbit-markdown"
foreach ($dir in "$root/DEBIAN", "$root/usr/bin", $lib, $doc, $icons, $apps) {
    [void][IO.Directory]::CreateDirectory($dir)
}
foreach ($name in 'fonts', 'models', 'rabbit', 'rabbit-cli') {
    Copy-Item -LiteralPath "$Base/$name" -Destination $lib -Recurse
}
foreach ($name in 'README.md', 'README.zh-CN.md', 'LICENSE', 'docs', 'assets', 'licenses') {
    Copy-Item -LiteralPath "$Base/$name" -Destination $doc -Recurse
}
Copy-RabbitModelNotes "$Base/models" "$doc/models"
foreach ($name in 'rabbit', 'rabbit-cli') {
    & chmod 755 "$lib/$name"
    if ($LASTEXITCODE) { throw "chmod failed: $name" }
    & ln -s "../lib/rabbit-markdown/$name" "$root/usr/bin/$name"
    if ($LASTEXITCODE) { throw "Link failed: $name" }
}
Copy-Item -LiteralPath "$PSScriptRoot/../../../assets/rabbit.svg" -Destination "$icons/rabbit-markdown.svg"
Copy-Item -LiteralPath "$PSScriptRoot/rabbit-markdown.desktop" -Destination $apps
& desktop-file-validate "$apps/rabbit-markdown.desktop"
if ($LASTEXITCODE) { throw 'Invalid desktop entry' }
$size = (& du -sk $root).Split("`t")[0]
$control = @"
Package: rabbit-markdown
Version: $Version
Section: editors
Priority: optional
Architecture: $debArch
Maintainer: BangBangLab <noreply@github.com>
Installed-Size: $size
Depends: libc6 (>= 2.39), libgcc-s1, libx11-6, libxkbcommon0, libxkbcommon-x11-0, libgl1, libwayland-client0, xdg-utils
Recommends: xdg-desktop-portal, pkexec
Homepage: https://github.com/BangBangLab/Rabbit-Markdown
Description: Native Markdown editor with local document conversion
 Edit rendered Markdown or source, typeset math and Mermaid diagrams,
 convert PDF, DOCX, HTML and LaTeX, and recognize scanned pages offline.
"@
[IO.File]::WriteAllText("$root/DEBIAN/control", $control.TrimEnd() + "`n")
& dpkg-deb --root-owner-group -Zxz -z5 --build $root $Destination
if ($LASTEXITCODE) { throw 'Could not build Debian package' }
$actual = & dpkg-deb --field $Destination Architecture
if ($LASTEXITCODE -or $actual -ne $debArch) { throw 'Unexpected Debian architecture' }
& dpkg-deb --extract $Destination "$Work/deb-readback"
if ($LASTEXITCODE) { throw 'Could not extract Debian package' }
foreach ($name in 'rabbit', 'rabbit-cli') {
    $path = "$Work/deb-readback/usr/bin/$name"
    if ((Get-FileHash -LiteralPath $path).Hash -ne (Get-FileHash -LiteralPath "$Base/$name").Hash) {
        throw "Debian package failed binary readback: $name"
    }
}
foreach ($name in 'README.zh-CN.md', 'assets/screenshots/editor-en.png', 'models/README.md', 'models/LICENSE-APACHE') {
    if (!(Test-Path -LiteralPath "$Work/deb-readback/usr/share/doc/rabbit-markdown/$name" -PathType Leaf)) {
        throw "Missing installed documentation: $name"
    }
}
$reported = & "$Work/deb-readback/usr/bin/rabbit-cli" --version
if ($LASTEXITCODE -or $reported -ne "Rabbit Markdown $Version") { throw 'Debian CLI failed' }
