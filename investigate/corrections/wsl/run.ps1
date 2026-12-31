<#
run.ps1: ws for Linux on a disk of Windows, in a WSL distribution made for it, on a GitHub-hosted runner. Never to be run
anywhere else. -Programs: a directory with the Linux builds of ws and of the stand-in for mise.
#>
#Requires -Version 7.0
param(
    [Parameter(Mandatory = $true)][string]$Programs,
    [Parameter(Mandatory = $true)][string]$Inside,
    [Parameter(Mandatory = $true)][string]$Probe,
    [Parameter(Mandatory = $true)][string]$Window
)
Set-StrictMode -Version 2.0
$ErrorActionPreference = 'Stop'
if ($env:GITHUB_ACTIONS -ne 'true' -or $env:RUNNER_ENVIRONMENT -ne 'github-hosted') { throw 'only on a GitHub-hosted runner' }
$env:WSL_UTF8 = '1'
$url = 'https://dl-cdn.alpinelinux.org/alpine/v3.22/releases/x86_64/alpine-minirootfs-3.22.8-x86_64.tar.gz'
$sum = '2d7f46af9b7e86ad64ebeba3fe9b75b62dd5b259e708afb2ab21268f627696e5'
$archive = Join-Path $env:RUNNER_TEMP 'alpine.tar.gz'
Invoke-WebRequest -UseBasicParsing -Uri $url -OutFile $archive
if ((Get-FileHash -Algorithm SHA256 $archive).Hash -ne $sum) { throw 'the archive is another one' }
function Get-Linux([string]$Path) {
    $full = [IO.Path]::GetFullPath($Path)
    return '/mnt/' + $full.Substring(0, 1).ToLowerInvariant() + $full.Substring(2).Replace('\', '/')
}
function Invoke-Wsl([string[]]$Words) {
    $ErrorActionPreference = 'Continue'
    & wsl.exe @Words 2>&1 | ForEach-Object { [Console]::Out.WriteLine('    ' + ([string]$_).Replace("`0", '')) }
    $script:code = $LASTEXITCODE
}
Invoke-Wsl @('--version')
$ran = 0
$failed = 0
foreach ($version in 2, 1) {
    "== WSL $version"
    $name = "ws-case-$version"
    $world = Join-Path $env:RUNNER_TEMP "ws-case-$version"
    [void][IO.Directory]::CreateDirectory((Join-Path $world 'home\d'))
    $to = Join-Path $world 'home\d'
    [void](New-Item -ItemType Junction -Path (Join-Path $world 'junction') -Value $to)
    & cmd.exe /c mklink /D (Join-Path $world 'dirlink') $to
    & cmd.exe /c mklink (Join-Path $world 'filelink') $to
    Invoke-Wsl @('--import', $name, (Join-Path $env:RUNNER_TEMP "disk-$version"), $archive, '--version', "$version")
    if ($script:code -ne 0) { "NOT SHOWN: WSL $version cannot import it here ($($script:code))"; continue }
    Invoke-Wsl @('-d', $name, '-e', '/bin/true')
    if ($script:code -ne 0) { "NOT SHOWN: WSL $version does not start here ($($script:code))"; continue }
    $ran++
    $files = Join-Path $env:RUNNER_TEMP "ws-probe-$version"
    [void][IO.Directory]::CreateDirectory($files)
    Invoke-Wsl @('-d', $name, '-e', '/bin/sh', (Get-Linux $Probe), (Get-Linux $files), (Get-Linux $Programs))
    '== as Windows sees it'
    foreach ($dir in Get-ChildItem -Directory -LiteralPath (Join-Path $files 'files')) {
        $all = @(Get-ChildItem -Force -LiteralPath $dir.FullName | ForEach-Object { "$($_.Name) ($($_.Length) bytes)" })
        "    $($dir.Name): $($all -join ', ')"
    }
    Invoke-Wsl @('-d', $name, '-e', '/bin/sh', (Get-Linux $Inside), (Get-Linux $world), (Get-Linux $Programs))
    if ($script:code -ne 0) { $failed++ }
    '== a registry that is being replaced'
    $other = Join-Path $env:RUNNER_TEMP "ws-window-$version"
    [void][IO.Directory]::CreateDirectory($other)
    Invoke-Wsl @('-d', $name, '-e', '/bin/sh', (Get-Linux $Window), (Get-Linux $other), (Get-Linux $Programs), '/root/window', "$version")
    if ($script:code -ne 0) { $failed++ }
    # (The same from the side of Windows: nothing of ws has come into the directory, or into the checkout.)
    $stray = @(Get-ChildItem -Recurse -Force -File -LiteralPath (Join-Path $world 'home') | Where-Object { $_.Name -ne 'a' -and $_.Name -ne 'config.toml' })
    if ($stray.Count) { $failed++; "FAIL $($stray.Count) other files in the home: $($stray.Name -join ', ')" } else { 'PASS no other file in the home, as Windows sees it' }
}
if (-not $ran) { throw 'no version of WSL runs here: nothing was shown' }
if ($failed) { "FAILED in $failed"; exit 1 }
"shown with $ran version(s) of WSL"
exit 0
