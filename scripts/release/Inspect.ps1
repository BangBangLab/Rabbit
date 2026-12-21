#requires -Version 7.2
# Inspect files without executing them. The checks also work on a different host OS.
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$Base,
    [Parameter(Mandatory)][string]$Id,
    [Parameter(Mandatory)][string]$Triple,
    [Parameter(Mandatory)][string]$Version
)
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot/Resources.ps1"
$system, $arch = $Id.Split('-')

function Assert-RabbitBinary([string]$File) {
    $reader = [IO.BinaryReader]::new([IO.File]::OpenRead($File))
    try {
        if ($reader.BaseStream.Length -lt 1MB) { throw "Truncated executable: $File" }
        switch ($system) {
            'windows' {
                if ($reader.ReadUInt16() -ne 0x5a4d) { throw 'Missing MZ header' }
                $reader.BaseStream.Position = 0x3c
                $reader.BaseStream.Position = $reader.ReadUInt32()
                if ($reader.ReadUInt32() -ne 0x4550) { throw 'Missing PE header' }
                $expected = @{x86 = 0x14c; amd64 = 0x8664; arm64 = 0xaa64}
                $machine = $reader.ReadUInt16()
            }
            'linux' {
                $class = if ($arch -eq 'x86') { 1 } else { 2 }
                if ($reader.ReadUInt32() -ne 0x464c457f -or $reader.ReadByte() -ne $class -or $reader.ReadByte() -ne 1) {
                    throw 'Incorrect ELF header'
                }
                $reader.BaseStream.Position = 18
                $expected = @{x86 = 3; amd64 = 62; arm64 = 183}
                $machine = $reader.ReadUInt16()
            }
            'macos' {
                if ($reader.ReadUInt32() -ne 0xfeedfacfL) { throw 'Missing 64-bit Mach-O header' }
                $expected = @{amd64 = 0x1000007; arm64 = 0x100000c}
                $machine = $reader.ReadUInt32()
            }
            default { throw "Unknown platform: $system" }
        }
        if ($machine -ne $expected[$arch]) { throw "Incorrect $Id CPU type $machine in $File" }
    } finally {
        $reader.Dispose()
    }
}

$resources = $Base
$programs = $Base
$gui = 'rabbit'
$cli = 'rabbit-cli'
# The published 1.0.4 archives used Chinese as the default. Store.ps1
# must still be able to validate those ZIPs after the README switch.
$translation = 'README.zh-CN.md'
if ($Version -eq '1.0.4' -and (Select-String -LiteralPath "$Base/README.md" -SimpleMatch '](README.en.md)' -Quiet)) {
    $translation = 'README.en.md'
}
$required = @('README.md', $translation, 'assets/screenshots/editor-en.png', 'models/README.md', 'models/LICENSE-APACHE',
    'docs/使用指南.md', 'docs/examples/研究笔记.md', 'docs/examples/城市里的自然观察.md',
    'docs/screenshots/editor.png', 'assets/guide.md', 'licenses/THIRD-PARTY.txt', 'licenses/README.md')
switch ($system) {
    'macos' {
        $programs = Join-Path $Base 'Rabbit.app/Contents/MacOS'
        $resources = Join-Path $Base 'Rabbit.app/Contents/Resources'
        $required += 'Rabbit.app/Contents/Resources/Rabbit.icns', 'Rabbit.app/Contents/_CodeSignature/CodeResources',
            'Rabbit.app/Contents/Resources/README.md', "Rabbit.app/Contents/Resources/$translation",
            'Rabbit.app/Contents/Resources/assets/guide.md', 'Rabbit.app/Contents/Resources/assets/screenshots/editor-en.png',
            'Rabbit.app/Contents/Resources/docs/使用指南.md', 'Rabbit.app/Contents/Resources/docs/examples/研究笔记.md',
            'Rabbit.app/Contents/Resources/licenses/THIRD-PARTY.txt'
        $plist = Get-Content -LiteralPath "$Base/Rabbit.app/Contents/Info.plist" -Raw
        if (!$plist.Contains("<string>$Version</string>")) { throw 'Incorrect app version' }
    }
    'windows' {
        $gui = 'Rabbit.exe'
        $cli = 'rabbit-cli.exe'
        if ($IsWindows) {
            & "$PSScriptRoot/windows/CheckVersion.ps1" -Path "$Base/$gui" -Version $Version
        }
    }
    'linux' { $required += 'Rabbit.png' }
}
foreach ($name in $required) {
    if (!(Test-Path -LiteralPath "$Base/$name" -PathType Leaf)) { throw "Missing $name" }
}
foreach ($item in $gui, $cli) { Assert-RabbitBinary "$programs/$item" }
Assert-RabbitLicense $Base
if ($resources -ne $Base) { Assert-RabbitLicense $resources }
$notice = Get-Content -LiteralPath "$Base/licenses/THIRD-PARTY.txt" -TotalCount 1
if ($notice -ne "Rabbit Markdown / Third-party notices for $Triple") { throw 'Wrong platform notices' }
Assert-RabbitHashes "$resources/fonts" $fontHashes
Assert-RabbitHashes "$resources/models/small" $modelHashes
if (!(Test-Path -LiteralPath "$resources/models/LICENSE-APACHE" -PathType Leaf)) { throw 'Missing model license' }
Write-Host "$Id executables, resources and notices verified."
