#requires -Version 7.2
# Dot-source this file so that Cargo inherits the SDK and test resource paths.
function Initialize-RabbitBuild(
    [string]$Project, [string]$Triple, [switch]$Offline
) {
    if ($Triple -like '*-windows-msvc') {
        if (!(Get-Command rc.exe -ErrorAction SilentlyContinue)) {
            $sdk = Join-Path ${env:ProgramFiles(x86)} 'Windows Kits/10/bin'
            # rc.exe runs on the host, including when targeting Win32.
            $cpu = if ([Runtime.InteropServices.RuntimeInformation]::OSArchitecture -eq 'Arm64') { 'arm64' } else { 'x64' }
            $rc = Get-ChildItem -LiteralPath $sdk -Directory |
                Where-Object Name -Match '^10\.0\.\d+\.\d+$' |
                Sort-Object { [version]$_.Name } -Descending |
                ForEach-Object { Join-Path $_.FullName "$cpu/rc.exe" } |
                Where-Object { Test-Path -LiteralPath $_ -PathType Leaf } | Select-Object -First 1
            if (!$rc) { throw 'Windows SDK resource compiler not found.' }
            $env:Path = "$(Split-Path -Parent $rc);$env:Path"
        }
    }
    if ($Triple -like '*-apple-darwin') { $env:MACOSX_DEPLOYMENT_TARGET = '12.0' }
    $env:RABBIT_FONT_DIR = Join-Path $Project '.tools/fonts'
    $env:RABBIT_MODEL_DIR = Join-Path $Project 'models'
    Assert-RabbitHashes "$env:RABBIT_MODEL_DIR/small" $modelHashes
    Initialize-RabbitFonts $env:RABBIT_FONT_DIR -Offline:$Offline
    # Proc macros and build scripts run on the host even for a 32-bit package.
    $hostTriple = (& rustc -vV | Select-String '^host: (.+)$').Matches[0].Groups[1].Value
    if (!$hostTriple) { throw 'Could not determine the Rust host triple.' }
    foreach ($platform in (@($Triple, $hostTriple) | Select-Object -Unique)) {
        $fetch = @('fetch', '--locked', '--target', $platform)
        if ($Offline) { $fetch += '--offline' }
        & cargo @fetch
        if ($LASTEXITCODE) { throw "Could not fetch locked dependencies for $platform" }
    }
}
