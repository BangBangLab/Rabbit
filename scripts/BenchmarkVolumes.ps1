#requires -Version 7.2
[CmdletBinding()]
param([ValidateRange(4,1024)][int]$MiB=128,[ValidateRange(0,8)][int]$Jobs=0,[switch]$All,[switch]$ReadAll,[switch]$Offline,[switch]$Keep)
$ErrorActionPreference='Stop'
$root=Split-Path -Parent $PSScriptRoot
$work=[IO.Path]::GetFullPath((Join-Path $root '.work'))
$token='volumes-'+[Guid]::NewGuid().ToString('N')
$folder=Join-Path $work $token
$cli=Join-Path $root 'target/release/rabbit-cli.exe'
Push-Location -LiteralPath $root
try {
    if (Test-Path -LiteralPath '.tools/cargo/bin/cargo.exe') {
        $env:CARGO_HOME=Join-Path $root '.tools/cargo'
        $env:RUSTUP_HOME=Join-Path $root '.tools/rustup'
        $env:PATH="$env:CARGO_HOME\bin;$env:PATH"
    }
    $params=@('build','--release','--locked','--bin','rabbit-cli')
    if($Offline){$params+='--offline'}
    & cargo @params
    if ($LASTEXITCODE) {throw 'CLI build failed.'}
    if (Test-Path -LiteralPath $folder) {throw 'Work path already exists.'}
    [void][IO.Directory]::CreateDirectory($folder)
    Write-Output "Samples in $folder"
    $source=Join-Path $folder '长篇观察笔记.md'
    function New-RabbitParagraph([string]$prefix) {
        $sentence='河岸边有一棵高大的树，枝头的**白头鹎**正在寻找果实。每隔三分钟记录一次方向和距离。'
        $text=$prefix
        while([Text.Encoding]::UTF8.GetByteCount($text+$sentence) -le 510){$text+=$sentence}
        $text+='记录' * [Math]::Floor((510-[Text.Encoding]::UTF8.GetByteCount($text))/6)
        $text+='.'*(510-[Text.Encoding]::UTF8.GetByteCount($text))
        return $text+"`n`n"
    }
    $body=[Text.Encoding]::UTF8.GetBytes((New-RabbitParagraph '') * 511)
    $stream=[IO.File]::OpenWrite($source)
    try {
        for ($k=1;$k -le 4*$MiB;$k++) {
            $head=New-RabbitParagraph ("# 观测点 {0:D4}`n`n样本 {0:D4}。" -f $k)
            $stream.Write([Text.Encoding]::UTF8.GetBytes($head))
            $stream.Write($body)
        }
        if($stream.Length -ne $MiB*1MB){throw 'Incorrect sample length.'}
    } finally {$stream.Dispose()}
    $hash=(Get-FileHash -LiteralPath $source -Algorithm SHA256).Hash
    function Measure-RabbitConversion([string[]]$Arguments) {
        $info=[Diagnostics.ProcessStartInfo]::new($cli)
        $info.UseShellExecute=$false
        $info.CreateNoWindow=$true
        $info.WindowStyle=[Diagnostics.ProcessWindowStyle]::Hidden
        $info.StandardOutputEncoding=[Text.Encoding]::UTF8
        $info.StandardErrorEncoding=[Text.Encoding]::UTF8
        $info.RedirectStandardOutput=$true
        $info.RedirectStandardError=$true
        foreach($arg in $Arguments){$info.ArgumentList.Add($arg)}
        $sw=[Diagnostics.Stopwatch]::StartNew()
        $process=[Diagnostics.Process]::Start($info)
        try {
            $stdout=$process.StandardOutput.ReadToEndAsync()
            $stderr=$process.StandardError.ReadToEndAsync()
            $peak=0L
            while(!$process.WaitForExit(10)) {
                $process.Refresh()
                if(!$process.HasExited) {
                    try {$peak=[Math]::Max($peak,$process.PeakWorkingSet64)}
                    catch [InvalidOperationException] {if (!$process.HasExited) {throw}}
                }
            }
            $sw.Stop()
            $out=$stdout.GetAwaiter().GetResult()
            $err=$stderr.GetAwaiter().GetResult()
            if($process.ExitCode){throw "$out $err"}
        }finally{$process.Dispose()}
        [pscustomobject]@{Seconds=$sw.Elapsed.TotalSeconds; PeakMiB=$peak/1MB; Output=$out; ErrorText=$err}
    }
    $formats=@('md','html','tex')
    if($All){$formats+='docx';$formats+='pdf'}
    foreach($fmt in $formats) {
        $dest=Join-Path $folder $fmt
        $measure=Measure-RabbitConversion @('split',$source,$dest,$fmt,'--jobs',"$Jobs")
        $files=@(Get-ChildItem -LiteralPath $dest -File -Filter "part-*.$fmt" | Sort-Object Name)
        $index=[IO.File]::ReadAllText((Join-Path $dest 'index.html'))
        if(!$files.Count -or ([regex]::Matches($index,'<li>')).Count -ne $files.Count){throw 'Missing volumes.'}
        foreach($file in $files){if(!$index.Contains($file.Name) -or $file.Length -eq 0){throw "Unlisted or empty $file"}}
        $total=($files|Measure-Object Length -Sum).Sum
        if($fmt -eq 'md') {
            $sum=[Security.Cryptography.IncrementalHash]::CreateHash([Security.Cryptography.HashAlgorithmName]::SHA256)
            try {
                foreach($file in $files){$sum.AppendData([IO.File]::ReadAllBytes($file.FullName))}
                if([Convert]::ToHexString($sum.GetHashAndReset()) -ne $hash){throw 'Reassembled bytes differ.'}
            } finally {$sum.Dispose()}
        }else{
            foreach($i in 0,($files.Count-1)){
                $check=Join-Path $folder "read-$fmt-$i.md"
                & $cli convert $files[$i].FullName $check *> $null
                if($LASTEXITCODE){throw "Readback failed for $fmt, $i"}
                $key=if($i -eq 0){'样本 0001'}else{'样本 {0:D4}' -f (4*$MiB)}
                if(![IO.File]::ReadAllText($check).Contains($key)){throw "Missing $key in $fmt, $i"}
            }
        }
        "input=$MiB MiB format=$fmt jobs=$Jobs parts=$($files.Count) seconds={0:F3} peak_mib={1:F2} output_mib={2:F2} verified=ok" -f ($measure.Seconds),($measure.PeakMiB),($total/1MB)
    }
    if ($ReadAll) {
        foreach ($fmt in $formats) {
            if ($fmt -eq 'md') {continue}
            $src=Join-Path $folder $fmt
            $back=Join-Path $folder "back-$fmt"
            $measure=Measure-RabbitConversion @('batch',$src,$back,'md','--jobs',"$Jobs")
            $measure.Output,$measure.ErrorText | Set-Content -LiteralPath (Join-Path $folder "read-all-$fmt.log") -Encoding utf8
            $restored=@(Get-ChildItem -LiteralPath $back -File -Filter 'part-*.md' | Sort-Object Name)
            $originals=@(Get-ChildItem -LiteralPath $src -File -Filter "part-*.$fmt")
            if($restored.Count -ne $originals.Count){throw "Missing imported parts for $fmt."}
            $sum=[Security.Cryptography.IncrementalHash]::CreateHash([Security.Cryptography.HashAlgorithmName]::SHA256)
            try {
                foreach ($file in $restored) {
                    $sum.AppendData([IO.File]::ReadAllBytes($file.FullName))
                    # Input chapters end with two LFs. Markdown imports end with one LF.
                    $sum.AppendData([byte[]]@(10))
                }
                $digest=[Convert]::ToHexString($sum.GetHashAndReset())
                if($digest -ne $hash){throw "Roundtrip mismatch for $fmt. Expected $hash, got $digest."}
            } finally {$sum.Dispose()}
            "read_all=$fmt parts=$($restored.Count) seconds={0:F3} peak_mib={1:F2} verified_sha256=$digest" -f ($measure.Seconds),($measure.PeakMiB)
        }
    }
    if(!$Keep){
        $path=(Resolve-Path -LiteralPath $folder).Path
        if([IO.Path]::GetDirectoryName($path) -ne $work -or [IO.Path]::GetFileName($path) -ne $token){throw 'Invalid work folder.'}
        Remove-Item -LiteralPath $path -Recurse -Force
    }
} finally {Pop-Location}
