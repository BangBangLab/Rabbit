#requires -Version 7.2
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$Base,
    [Parameter(Mandatory)][string]$Work,
    [Parameter(Mandatory)][string]$Package
)
$ErrorActionPreference = 'Stop'
if (!$IsMacOS -or $env:RUNNER_ENVIRONMENT -ne 'github-hosted') { throw 'Requires a hosted Mac runner' }
$app = '/Applications/Rabbit.app'
if (Test-Path -LiteralPath $app) { throw 'Rabbit is already installed' }
$env:RABBIT_FONT_DIR = $null
$env:RABBIT_MODEL_DIR = $null
& sudo installer -pkg $Package -target /
if ($LASTEXITCODE) { throw 'PKG installation failed' }
& codesign --verify --deep --strict --verbose $app
if ($LASTEXITCODE) { throw 'Installed app signature failed' }
& "$app/Contents/MacOS/rabbit-cli" convert "$Base/docs/examples/研究笔记.md" "$Work/pkg-installed.pdf"
if ($LASTEXITCODE) { throw 'Installed CLI conversion failed' }
$preferences = Join-Path $HOME 'Library/Application Support/RabbitMarkdown/preferences.json'
function Test-FinderOpen([string]$Name, [switch]$NewWindow) {
    $sample = Join-Path $Work $Name
    Copy-Item -LiteralPath "$Base/docs/examples/研究笔记.md" -Destination $sample
    $options = @('-a', $app, $sample)
    if ($NewWindow) { $options = @('-n') + $options }
    & open @options
    if ($LASTEXITCODE) { throw "Finder could not launch $Name" }
    # A recent entry is only persisted after the app successfully opens the
    # document. The second call must go through the already running app.
    for ($i = 0; $i -lt 60; $i++) {
        if (Test-Path -LiteralPath $preferences) {
            $state = Get-Content -Raw -LiteralPath $preferences | ConvertFrom-Json
            if ($state.recent -and (Split-Path -Leaf $state.recent[0]) -ceq $Name) {
                Write-Host "Finder opened $Name"
                return
            }
        }
        Start-Sleep -Milliseconds 500
    }
    throw "Rabbit did not record the document sent by Finder: $Name"
}
try {
    Test-FinderOpen 'First note.md' -NewWindow
    Test-FinderOpen '第二份笔记.markdown'
} finally {
    Get-Process -Name rabbit -ErrorAction SilentlyContinue |
        Where-Object Path -CEQ "$app/Contents/MacOS/rabbit" | Stop-Process
}
# The hosted machine is discarded after the job. Check removal by moving
# just the newly installed application out of /Applications.
& sudo mv $app "$Work/removed.app"
if ($LASTEXITCODE -or (Test-Path -LiteralPath $app)) { throw 'Could not remove test app' }
& sudo pkgutil --forget com.github.BangBangLab.Rabbit
if ($LASTEXITCODE) { throw 'Could not remove test receipt' }
