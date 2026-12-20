#requires -Version 7.2
# Test the real desktop executable's anonymous pipes. The deliberately inert
# fixture is never installed and the worker never receives an install commit.
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$Editor,
    [Parameter(Mandatory)][string]$Id,
    [Parameter(Mandatory)][string]$Work
)
$ErrorActionPreference = 'Stop'
$editorPath = (Resolve-Path -LiteralPath $Editor).Path
$homeDir = [IO.Directory]::CreateDirectory((Join-Path $Work ('handoff-' + [Guid]::NewGuid().ToString('N')))).FullName
$cache = if ($IsMacOS) { Join-Path $homeDir 'Library/Caches' } else { $homeDir }
$updates = [IO.Directory]::CreateDirectory((Join-Path $cache 'RabbitMarkdown/updates')).FullName
$ext = if ($IsWindows) { 'msi' } elseif ($IsMacOS) { 'pkg' } else { 'deb' }
$version = '999.0.0'
$target = Join-Path $updates "Rabbit-$version-$Id.$ext"
$fixture = [Text.Encoding]::UTF8.GetBytes('Rabbit 更新安全检查')
[IO.File]::WriteAllBytes($target, $fixture)
$hash = [Security.Cryptography.SHA256]::HashData($fixture)
foreach ($case in 'valid', 'changed') {
    if ($case -eq 'changed') { $hash[0] = $hash[0] -bxor 255 }
    $request = @{
        version = $version; size = $fixture.Length; digest = [int[]]$hash; previous = $editorPath
        workspace = @{
            tabs = @(); active = 0; folder = (Join-Path $homeDir '中文 文稿')
            untitled = 1; focus = $false; size = @(1024,768); maximized = $false; fullscreen = $false
        }
    }
    $bytes = [Text.Encoding]::UTF8.GetBytes(($request | ConvertTo-Json -Depth 8 -Compress))
    $info = [Diagnostics.ProcessStartInfo]::new($editorPath)
    $info.UseShellExecute = $false
    $info.CreateNoWindow = $true
    $info.RedirectStandardInput = $true
    $info.RedirectStandardOutput = $true
    $info.RedirectStandardError = $true
    $info.ArgumentList.Add('--rabbit-handoff')
    $info.Environment['RABBIT_INTERNAL_RESTART'] = 'install-v1'
    $info.Environment['LOCALAPPDATA'] = $homeDir
    $info.Environment['HOME'] = $homeDir
    $info.Environment['XDG_CACHE_HOME'] = $homeDir
    $child = [Diagnostics.Process]::Start($info)
    try {
        $inputPipe = $child.StandardInput.BaseStream
        $inputPipe.Write([BitConverter]::GetBytes([int]$bytes.Length), 0, 4)
        $inputPipe.Write($bytes, 0, $bytes.Length)
        $inputPipe.Flush()
        # Closing without commit means Cancel, even with verified bytes.
        $inputPipe.Close()
        if (!$child.WaitForExit(15000)) { throw 'The updater did not stop after cancellation.' }
        $reply = $child.StandardOutput.ReadToEnd()
        $details = $child.StandardError.ReadToEnd()
        if ($child.ExitCode -ne 0 -or ($case -eq 'valid' -and $reply -cne 'OK01') -or
            ($case -eq 'changed' -and $reply)) {
            throw "Update handoff failed for $Id ($case) with exit code $($child.ExitCode). $details"
        }
        if ((Get-FileHash -LiteralPath $target).Hash -ne [Convert]::ToHexString([Security.Cryptography.SHA256]::HashData($fixture))) {
            throw 'Update test modified the input.'
        }
    } finally {
        $child.Dispose()
    }
}
Write-Host "Verified $Id update handshake, cancellation and corrupt package rejection."
