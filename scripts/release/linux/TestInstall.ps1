#requires -Version 7.2
# System install tests run only on disposable GitHub-hosted runners.
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$Package,
    [Parameter(Mandatory)][string]$Work,
    [Parameter(Mandatory)][string]$Version,
    [hashtable]$Baseline
)
$ErrorActionPreference = 'Stop'
if (!$IsLinux -or $env:RUNNER_ENVIRONMENT -ne 'github-hosted') { throw 'Requires a hosted Linux runner' }
if (Test-Path -LiteralPath '/usr/bin/rabbit') { throw 'Rabbit is already installed' }
$arch = & dpkg-deb --field $Package Architecture
if ($LASTEXITCODE -or $arch -notin 'amd64','i386','arm64') { throw 'Invalid package architecture' }
$env:DEBIAN_FRONTEND = 'noninteractive'
function Install-RabbitDeb([string]$Path, [string]$Expected) {
    & sudo apt-get -o Acquire::Retries=3 install -y --no-install-recommends $Path
    if ($LASTEXITCODE) { throw "DEB installation failed: $Expected" }
    $reported = & /usr/bin/rabbit-cli --version
    if ($LASTEXITCODE -or $reported -ne "Rabbit Markdown $Expected") { throw 'Incorrect installed DEB version' }
}
if ($Baseline) { Install-RabbitDeb $Baseline.Package $Baseline.Version }
Install-RabbitDeb $Package $Version
try {
    . "$PSScriptRoot/../Resources.ps1"
    Assert-RabbitLicense '/usr/share/doc/rabbit-markdown'
    $env:RABBIT_FONT_DIR = $null
    $env:RABBIT_MODEL_DIR = $null
    $env:XDG_CONFIG_HOME = "$Work/desktop-profile"
    [void][IO.Directory]::CreateDirectory($env:XDG_CONFIG_HOME)
    & /usr/bin/rabbit-cli convert /usr/share/doc/rabbit-markdown/docs/examples/研究笔记.md "$Work/installed.pdf"
    if ($LASTEXITCODE) { throw 'Installed CLI conversion failed' }
    & /usr/bin/rabbit-cli convert "$PSScriptRoot/../../../tests/fixtures/paper.tif" "$Work/installed.md"
    if ($LASTEXITCODE -or !(Select-String -LiteralPath "$Work/installed.md" -Pattern '123456')) {
        throw 'Installed OCR model failed'
    }
    & xdg-mime default rabbit-markdown.desktop text/markdown
    if ($LASTEXITCODE) { throw 'Could not set MIME handler in temporary profile' }
    $handler = & xdg-mime query default text/markdown
    if ($LASTEXITCODE -or $handler -ne 'rabbit-markdown.desktop') { throw "Unexpected MIME handler $handler" }
} finally {
    & sudo dpkg --purge "rabbit-markdown:$arch"
    if ($LASTEXITCODE) { throw 'DEB removal failed' }
}
if (Test-Path -LiteralPath /usr/lib/rabbit-markdown) { throw 'DEB left files behind' }
