# Install or upgrade `disk-tools` on Windows from a release: what install.sh does elsewhere.
#
#   install.ps1            the latest release
#   install.ps1 v0.8.0     that one; an older one is a rollback
#
# From the studio's Artifact Keeper, read anonymously on the studio's network. `SHA256SUMS` guards
# against a damaged download, not a substituted one. Nothing is written to the person's
# environment; the line PATH needs is printed. Windows PowerShell 5.1 runs it as well as `pwsh`.
#
# The layout is `disk-tools version`'s: <root>\versions\v<version>\ holds the program, and
# <root>\current, a junction, points at the version in use. PATH names <root>\current.
#
# DISK_TOOLS_ROOT moves the root (default %LOCALAPPDATA%\Programs\disk-tools; `disk-tools version`
# reads it too), DISK_TOOLS_RELEASES the base read from, DISK_TOOLS_TARGET the target (default this machine's).

param([Parameter(Position = 0)][string]$Tag)

$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
# 5.1 draws a progress bar per chunk, which slows a download many times over.
$ProgressPreference = 'SilentlyContinue'

$base = if ($env:DISK_TOOLS_RELEASES) { $env:DISK_TOOLS_RELEASES } else { 'https://packages.kreskiyan.com/api/v1/repositories/generic-releases-disk-tools/download/' }
$root = if ($env:DISK_TOOLS_ROOT) { $env:DISK_TOOLS_ROOT } else { Join-Path $env:LOCALAPPDATA 'Programs\disk-tools' }

function Stop-Install([string]$Why) { [Console]::Error.WriteLine("install: $Why"); exit 1 }

# One file into a path. A 429, a 5xx or a host not reached is asked again, 5, 10, 20 and 40 seconds
# apart: the set limits anonymous requests.
function Get-File([string]$Path, [string]$Into, [string]$Missing) {
    $url = "$($base.TrimEnd('/'))/$Path"
    foreach ($wait in 5, 10, 20, 40, 0) {
        try { Invoke-WebRequest -UseBasicParsing -Uri $url -OutFile $Into; return } catch {
            $response = if ($_.Exception.PSObject.Properties['Response']) { $_.Exception.Response }
            $status = if ($response) { [int]$response.StatusCode } else { 0 }
            if ($status -notin 0, 429, 500, 502, 503, 504 -or -not $wait) { Stop-Install "$Missing ($url answered $status)" }
        }
        Start-Sleep -Seconds $wait
    }
}

$target = if ($env:DISK_TOOLS_TARGET) { $env:DISK_TOOLS_TARGET } else {
    # A 32-bit PowerShell says x86 of itself and the machine's own in the other variable.
    $arch = if ($env:PROCESSOR_ARCHITEW6432) { $env:PROCESSOR_ARCHITEW6432 } else { $env:PROCESSOR_ARCHITECTURE }
    switch ($arch) {
        'AMD64' { 'x86_64-pc-windows-gnu' }
        'ARM64' { 'aarch64-pc-windows-gnullvm' }
        default { Stop-Install "no package for Windows on $arch" }
    }
}

$work = Join-Path ([IO.Path]::GetTempPath()) "disk-tools-install-$PID"
New-Item -ItemType Directory -Force $work | Out-Null
try {
    if (-not $Tag) {
        $index = Join-Path $work 'index.json'
        Get-File 'index.json' $index "could not read the index: on the studio's network?"
        $latest = (Get-Content -Raw $index | ConvertFrom-Json).PSObject.Properties['latest']
        if (-not $latest) { Stop-Install 'the index names no latest release' }
        $Tag = $latest.Value
    }
    $Tag = "v$($Tag.TrimStart('v'))"

    $archive = "disk-tools-$Tag-$target.zip"
    $sums = Join-Path $work 'SHA256SUMS'
    Get-File "disk-tools/$Tag/SHA256SUMS" $sums "no release $Tag"
    $want = foreach ($line in Get-Content $sums) {
        $hash, $name = $line -split '\s+', 2
        if ($name -ceq $archive) { $hash }
    }
    if (-not $want) { Stop-Install "no package of $Tag for $target" }
    $zip = Join-Path $work $archive
    Get-File "disk-tools/$Tag/$archive" $zip "could not download $archive"
    if ((Get-FileHash -Algorithm SHA256 $zip).Hash -ne $want) {
        Stop-Install "$archive does not match its SHA-256 in SHA256SUMS: a damaged download"
    }

    Expand-Archive -Path $zip -DestinationPath (Join-Path $work 'unpacked') -Force
    $installed = Join-Path (Join-Path $root 'versions') $Tag
    New-Item -ItemType Directory -Force $installed | Out-Null
    # Windows refuses to overwrite a program that runs: said by the copy itself, the old one stays.
    Copy-Item -Force (Join-Path $work 'unpacked/disk-tools.exe') (Join-Path $installed 'disk-tools.exe')
    $current = Join-Path $root 'current'
    # The link goes, never what it points at: `Remove-Item` on a junction could empty the version.
    if (Test-Path $current) { [IO.Directory]::Delete($current) }
    # Off Windows only the tests run this, and there are no junctions there.
    $kind = if ($env:OS -eq 'Windows_NT') { 'Junction' } else { 'SymbolicLink' }
    New-Item -ItemType $kind -Path $current -Target $installed | Out-Null
} finally {
    Remove-Item -Recurse -Force $work -ErrorAction SilentlyContinue
}

"installed disk-tools $Tag ($target) into $root"
'to update: disk-tools version add latest --set'
if (($env:PATH -split [IO.Path]::PathSeparator) -notcontains $current) {
    'add it to PATH, once, for this account:'
    "    [Environment]::SetEnvironmentVariable('Path', '$current;' + [Environment]::GetEnvironmentVariable('Path', 'User'), 'User')"
}
