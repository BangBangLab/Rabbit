#requires -Version 7.2
[CmdletBinding()]
param([int[]]$Sizes=@(1024,2048,4096),[switch]$Offline,[switch]$Split,[int]$LegacyMiB=0)
$ErrorActionPreference='Stop'
$root=Split-Path -Parent $PSScriptRoot
$selected=$env:RABBIT_BENCH_MIB
$prevSplit=$env:RABBIT_BENCH_SPLIT
$prevLegacy=$env:RABBIT_LEGACY_MIB
$prevEncoding=$env:RABBIT_LEGACY_ENCODING
Push-Location -LiteralPath $root
try {
    if(Test-Path -LiteralPath '.tools/cargo/bin/cargo.exe'){
        $env:CARGO_HOME=Join-Path $root '.tools/cargo'
        $env:RUSTUP_HOME=Join-Path $root '.tools/rustup'
        $env:Path = "$env:CARGO_HOME\bin;$env:Path"
    }
    $build=@('--release','--locked')
    if ($Offline) {$build+='--offline'}
    foreach ($n in $Sizes) {if($n -lt 4 -or $n -gt 8192) {throw 'Sizes must be 4 to 8192 MiB.'}}
    if ($LegacyMiB -ne 0 -and ($LegacyMiB -lt 16 -or $LegacyMiB -gt 4096)) {throw 'LegacyMiB must be 16 to 4096.'}
    & cargo build @build --bin rabbit-cli
    if ($LASTEXITCODE) {throw 'Release build failed.'}
    function Get-RabbitTest([string[]]$Selection) {
        $log=& cargo test @build @Selection --message-format=json --no-run
        if ($LASTEXITCODE) {throw 'Test build failed.'}
        foreach ($line in $log) {
            if ($line -notmatch '"executable":"') {continue}
            $result=ConvertFrom-Json -InputObject $line
            if ($result.profile.test -and $result.executable) {return $result.executable}
        }
        throw 'Test binary was not found.'
    }
    function Invoke-RabbitMeasurement([string]$Program,[string[]]$Parameters,[string]$Verify) {
        $info=[Diagnostics.ProcessStartInfo]::new($Program)
        $info.UseShellExecute=$false
        $info.CreateNoWindow=$true
        $info.WindowStyle=[Diagnostics.ProcessWindowStyle]::Hidden
        $info.RedirectStandardOutput=$true
        $info.RedirectStandardError=$true
        $info.StandardOutputEncoding=[Text.Encoding]::UTF8
        $info.StandardErrorEncoding=[Text.Encoding]::UTF8
        foreach($arg in $Parameters){$info.ArgumentList.Add($arg)}
        $process=[Diagnostics.Process]::Start($info)
        try {
            $stdout=$process.StandardOutput.ReadToEndAsync()
            $stderr=$process.StandardError.ReadToEndAsync()
            $peak=0L
            while (!$process.WaitForExit(10)) {
                $process.Refresh()
                if (!$process.HasExited) {
                    try {$peak=[Math]::Max($peak,$process.PeakWorkingSet64)}
                    catch [InvalidOperationException] {if (!$process.HasExited) {throw}}
                }
            }
            $out=$stdout.GetAwaiter().GetResult()
            $err=$stderr.GetAwaiter().GetResult()
            if ($process.ExitCode -or !$out.Contains($Verify)) {throw "$out $err"}
            $out -split "\r?\n" | Where-Object {$_ -match '^(size=|open=|500 |elapsed |dense |egui |256 |100 |Finished scans|legacy )'}
            "Sampled peak working set: {0:F2} MiB" -f ($peak/1MB)
        } finally {$process.Dispose()}
    }
    $view=Get-RabbitTest @('--bin','rabbit')
    $dense=Get-RabbitTest @('--test','dense')
    [System.Environment]::OSVersion.VersionString
    if($IsWindows) {(Get-ItemProperty -LiteralPath 'HKLM:\HARDWARE\DESCRIPTION\System\CentralProcessor\0' -Name ProcessorNameString).ProcessorNameString}
    & rustc -V
    Invoke-RabbitMeasurement $dense @('dense_structure_typing','--nocapture') 'dense 20000'
    foreach ($size in $Sizes) {
        $env:RABBIT_BENCH_MIB=$size.ToString()
        $env:RABBIT_BENCH_SPLIT=$null
        Invoke-RabbitMeasurement (Join-Path $root 'target/release/rabbit-cli.exe') @('bench',"$size") "size=$size MiB"
        Invoke-RabbitMeasurement $view @('large_viewport_benchmark','--nocapture') 'Finished scans'
        if ($Split) {
            $env:RABBIT_BENCH_SPLIT='1'
            Invoke-RabbitMeasurement $view @('large_viewport_benchmark','--nocapture') 'Finished scans'
        }
    }
    if ($LegacyMiB -gt 0) {
        $env:RABBIT_LEGACY_MIB=$LegacyMiB.ToString()
        foreach ($enc in @('le','be','gb')) {
            $env:RABBIT_LEGACY_ENCODING=$enc
            Invoke-RabbitMeasurement $view @('legacy_viewport_benchmark','--nocapture') 'verified=all-bytes'
        }
    }
} finally {
    $env:RABBIT_BENCH_MIB=$selected
    $env:RABBIT_BENCH_SPLIT=$prevSplit
    $env:RABBIT_LEGACY_MIB=$prevLegacy
    $env:RABBIT_LEGACY_ENCODING=$prevEncoding
    Pop-Location
}
