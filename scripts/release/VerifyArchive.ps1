#requires -Version 7.2
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$Archive,
    [Parameter(Mandatory)][string]$Id,
    [Parameter(Mandatory)][string]$Triple,
    [Parameter(Mandatory)][string]$Version
)
$ErrorActionPreference = 'Stop'
$project = Split-Path -Parent (Split-Path -Parent $PSScriptRoot)
$work = Join-Path $project ('.work/verify-' + [Guid]::NewGuid().ToString('N'))
[void][IO.Directory]::CreateDirectory($work)
$base = Join-Path $work 'Rabbit'
switch ($Id.Split('-')[0]) {
    'macos' {
        if (!$IsMacOS) { throw 'Verify macOS archives on macOS.' }
        & ditto -x -k $Archive $work
        if ($LASTEXITCODE) { throw 'Unzip failed' }
        & codesign --verify --strict --deep --verbose "$base/Rabbit.app"
        if ($LASTEXITCODE) { throw 'Signature check failed after extraction' }
        $cli = "$base/Rabbit.app/Contents/MacOS/rabbit-cli"
    }
    'linux' {
        if (!$IsLinux) { throw 'Verify Linux archives on Linux.' }
        & tar -xzf $Archive -C $work
        if ($LASTEXITCODE) { throw 'Extraction failed' }
        foreach ($file in 'rabbit', 'rabbit-cli') {
            & /usr/bin/test -x "$base/$file"
            if ($LASTEXITCODE) { throw "Missing execute permission on $file" }
            $libraries = & ldd "$base/$file"
            if ($LASTEXITCODE -or ($libraries -match 'not found')) { throw "Unresolved dependencies: $libraries" }
        }
        $cli = "$base/rabbit-cli"
    }
    'windows' {
        if (!$IsWindows) { throw 'Verify Windows archives on Windows.' }
        [IO.Compression.ZipFile]::ExtractToDirectory($Archive, $work)
        $cli = "$base/rabbit-cli.exe"
    }
    default { throw "Unknown target $Id" }
}
& "$PSScriptRoot/Inspect.ps1" -Base $base -Id $Id -Triple $Triple -Version $Version
& "$PSScriptRoot/Smoke.ps1" -Cli $cli -Base $base -Fixtures "$project/tests/fixtures" -Work "$work/checks" -Version $Version
$editor = Join-Path (Split-Path -Parent $cli) $(if ($IsWindows) { 'Rabbit.exe' } else { 'rabbit' })
& "$PSScriptRoot/TestUpdateHandoff.ps1" -Editor $editor -Id $Id -Work $work
Write-Host "Verified $Archive in $work"
