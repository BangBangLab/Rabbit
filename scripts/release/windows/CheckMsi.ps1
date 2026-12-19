#requires -Version 7.2
# Inspect the MSI database and evaluate native UI conditions without installing.
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$Path,
    [Parameter(Mandatory)][string]$Arch,
    [Parameter(Mandatory)][string]$Version,
    [Parameter(Mandatory)][string]$Base
)
$ErrorActionPreference = 'Stop'
$installer = New-Object -ComObject WindowsInstaller.Installer
$db = $installer.OpenDatabase($Path, 0)
function Read-RabbitMsi([string]$Query) {
    $view = $db.OpenView($Query)
    try {
        [void]$view.Execute()
        while ($row = $view.Fetch()) { $row.StringData(1) }
    } finally {
        [void]$view.Close()
    }
}

$platform = @{x86 = 'Intel'; amd64 = 'x64'; arm64 = 'Arm64'}[$Arch]
if ($db.SummaryInformation(0).Property(7) -ne "$platform;2052") { throw 'Invalid MSI platform or language' }
$files = @(Read-RabbitMsi 'SELECT `FileName` FROM `File`')
if ($files.Count -ne @(Get-ChildItem -LiteralPath $Base -File -Recurse).Count) { throw 'MSI file count mismatch' }
foreach ($name in 'Rabbit.exe','rabbit-cli.exe','研究笔记.md','rec.onnx','NotoSansCJKsc-Regular.otf') {
    if (!($files | Where-Object { $_.Split('|')[-1] -eq $name })) { throw "MSI missing $name" }
}
$keys = @(Read-RabbitMsi 'SELECT `Key` FROM `Registry`')
if ($keys -match 'UserChoice' -or $keys -match '\\Classes\\\.(md|markdown)$') {
    throw 'Installer must not force a default file association'
}
$choice = Read-RabbitMsi 'SELECT `Condition` FROM `ControlEvent` WHERE `Dialog_` = ''ExitDialog'' AND `Control_` = ''Finish'' AND `Argument` = ''OpenDefaultApps'''
if (!$choice) { throw 'Missing default editor finish action' }
$session = $installer.OpenPackage($Path, 1)
try {
    if ($session.Property('ProductVersion') -ne $Version) { throw 'MSI version mismatch' }
    if ($session.Property('WIXUI_EXITDIALOGOPTIONALCHECKBOX') -ne '1') { throw 'Default editor must be preselected' }
    foreach ($case in @(
        @{ ui = '5'; checked = '1'; installed = ''; expected = 1 },
        @{ ui = '5'; checked = ''; installed = ''; expected = 0 },
        @{ ui = '2'; checked = '1'; installed = ''; expected = 0 },
        @{ ui = '5'; checked = '1'; installed = '1'; expected = 0 }
    )) {
        $session.Property('UILevel') = $case.ui
        $session.Property('WIXUI_EXITDIALOGOPTIONALCHECKBOX') = $case.checked
        $session.Property('Installed') = $case.installed
        if ($session.EvaluateCondition($choice) -ne $case.expected) { throw 'Incorrect default-editor UI condition' }
    }
} finally {
    [void][Runtime.InteropServices.Marshal]::FinalReleaseComObject($session)
    [void][Runtime.InteropServices.Marshal]::FinalReleaseComObject($db)
    [void][Runtime.InteropServices.Marshal]::FinalReleaseComObject($installer)
}
Write-Host "MSI verified. $($files.Count) files. Checked, unchecked, unattended and maintenance paths passed."
