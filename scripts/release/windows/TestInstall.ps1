#requires -Version 7.2
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$Base,
    [Parameter(Mandatory)][string]$Destination,
    [Parameter(Mandatory)][string]$Arch,
    [Parameter(Mandatory)][string]$Work,
    [Parameter(Mandatory)][string]$Version,
    [hashtable]$Baseline
)
$ErrorActionPreference = 'Stop'
if (!$IsWindows -or $env:RUNNER_ENVIRONMENT -ne 'github-hosted') { throw 'Requires a hosted Windows runner' }
$env:RABBIT_FONT_DIR = $null
$env:RABBIT_MODEL_DIR = $null
$msi = "$Destination.msi"
$exe = "$Destination-setup.exe"
$msiexec = Join-Path $env:SystemRoot 'System32/msiexec.exe'
$programs = [Environment]::GetFolderPath('CommonPrograms')
$shortcut = Join-Path $programs 'Rabbit Markdown.lnk'
$programFiles = if ($Arch -eq 'x86') { ${env:ProgramFiles(x86)} } else { $env:ProgramFiles }
$installed = Join-Path $programFiles 'Rabbit Markdown'
if ((Test-Path -LiteralPath $installed) -or (Test-Path -LiteralPath $shortcut)) { throw 'Rabbit is already installed' }

function Invoke-RabbitSetup([string]$Program, [string]$Options, [string]$Log) {
    $result = Start-Process -FilePath $Program -ArgumentList $Options -WindowStyle Hidden -Wait -PassThru
    if ($result.ExitCode -notin 0, 3010) {
        if (Test-Path -LiteralPath $Log) {
            Get-Content -LiteralPath $Log -Tail 40
            Select-String -LiteralPath $Log -Pattern 'Return value 3|Error 1[0-9]{3}' -Context 4,1 | Select-Object -First 3
        }
        throw "Installer failed ($($result.ExitCode)): $Program"
    }
}

$cli = Join-Path $installed 'rabbit-cli.exe'
$kinds = @('msi', 'exe')
if ($Baseline) {
    $log = Join-Path $Work 'baseline-install.log'
    Invoke-RabbitSetup $Baseline.Package "-install -quiet -norestart -log `"$log`"" $log
    $reported = & $cli --version
    if ($LASTEXITCODE -or $reported -ne "Rabbit Markdown $($Baseline.Version)") { throw 'Baseline EXE installation failed' }
    $kinds = @('msi')
}

foreach ($kind in $kinds) {
    $log = Join-Path $Work "$kind-install.log"
    if ($kind -eq 'msi' -and $Baseline) {
        # Exercise Rabbit's real runas / MSI path on the disposable hosted
        # machine. The caller still verifies every installed file below.
        $target = Get-Content -LiteralPath "$PSScriptRoot/../targets.json" -Raw | ConvertFrom-Json |
            Where-Object id -eq "windows-$Arch"
        $env:RABBIT_HOSTED_UPGRADE_MSI = $msi
        try {
            $test = 'app::updates::install::system::hosted_windows_msi_upgrade'
            & cargo test --frozen --release --target $target.triple --bin rabbit -- --ignored --exact $test --color never |
                Tee-Object -Variable report
            if ($LASTEXITCODE -or "test $test ... ok" -cnotin $report) { throw 'Native Windows update failed or did not run.' }
        } finally {
            $env:RABBIT_HOSTED_UPGRADE_MSI = $null
        }
    } elseif ($kind -eq 'msi') {
        Invoke-RabbitSetup $msiexec "/i `"$msi`" /qn /norestart /L*v `"$log`"" $log
    } else {
        Invoke-RabbitSetup $exe "-install -quiet -norestart -log `"$log`"" $log
    }
    try {
        if (!(Test-Path -LiteralPath $shortcut)) { throw 'Missing Start menu shortcut' }
        $shell = New-Object -ComObject WScript.Shell
        $target = $shell.CreateShortcut($shortcut).TargetPath
        if ($target -ne (Join-Path $installed 'Rabbit.exe')) { throw "Bad shortcut: $target" }
        foreach ($file in Get-ChildItem -LiteralPath $Base -File -Recurse) {
            $path = Join-Path $installed ([IO.Path]::GetRelativePath($Base, $file.FullName))
            if ((Get-FileHash -LiteralPath $path).Hash -ne (Get-FileHash -LiteralPath $file.FullName).Hash) {
                throw "Incorrect installed file: $path"
            }
        }
        $classes = 'Registry::HKEY_LOCAL_MACHINE\SOFTWARE\Classes\RabbitMarkdown.Document'
        $command = (Get-Item -LiteralPath "$classes\shell\open\command").GetValue('')
        if ($command -ne "`"$installed\Rabbit.exe`" `"%1`"") { throw "Bad open command: $command" }
        # Read the same registry view that this package registered. A Win32
        # MSI writes its application capabilities to the 32-bit view on x64.
        $view = if ($Arch -eq 'x86') { 'Registry32' } else { 'Registry64' }
        $machine = [Microsoft.Win32.RegistryKey]::OpenBaseKey('LocalMachine', $view)
        $registered = $machine.OpenSubKey('SOFTWARE\RegisteredApplications')
        $handlers = $null
        try {
            $capabilities = $registered.GetValue('Rabbit Markdown')
            if ($capabilities -ne 'Software\BangBangLab\Rabbit\Capabilities') { throw 'Missing RegisteredApplications entry' }
            $handlers = $machine.OpenSubKey("$capabilities\FileAssociations")
            foreach ($ext in '.md', '.markdown') {
                if ($handlers.GetValue($ext) -ne 'RabbitMarkdown.Document') { throw "Missing association for $ext" }
            }
        } finally {
            if ($handlers) { $handlers.Dispose() }
            if ($registered) { $registered.Dispose() }
            $machine.Dispose()
        }
        $reported = & $cli --version
        if ($LASTEXITCODE -or $reported -ne "Rabbit Markdown $Version") { throw 'Installed CLI failed' }
        & $cli convert "$installed/docs/examples/研究笔记.md" "$Work/$kind-installed.pdf"
        if ($LASTEXITCODE) { throw 'Installed PDF conversion failed' }
    } finally {
        $log = Join-Path $Work "$kind-remove.log"
        if ($kind -eq 'msi') {
            Invoke-RabbitSetup $msiexec "/x `"$msi`" /qn /norestart /L*v `"$log`"" $log
        } else {
            Invoke-RabbitSetup $exe "-uninstall -quiet -norestart -log `"$log`"" $log
        }
    }
    if ((Test-Path -LiteralPath $shortcut) -or (Test-Path -LiteralPath "$installed/Rabbit.exe")) {
        throw "$kind uninstall left an executable or shortcut"
    }
    Write-Host "$kind install, file hashes, shortcuts, file handler, conversion and uninstall passed."
}
