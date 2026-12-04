# ws-install-check.ps1 - can a fresh Windows machine get the pinned ws program through mise?
#
# Run by .github/workflows/ws-compat.yml on a throwaway Windows runner, from Windows PowerShell
# 5.1, on a tree whose config.toml pins the tool and whose mise.lock locks it. It copies the
# checkout to %USERPROFILE%\.config\mise, so it refuses to run unless
# WS_INSTALL_CHECK_DISPOSABLE=1 says the profile is disposable. Never run it on a workstation.
#
#   $env:WS_INSTALL_CHECK_DISPOSABLE = '1'; .\scripts\ws-install-check.ps1 -Case cold, tamper
#
# Cases:
#   cold    `mise install` of the one tool, under locked = true and before miserc.toml exists
#   tamper  a changed checksum in the lock makes the install fail and leave nothing
#
# Each case prints `ok <case>: ...` or `FAIL <case>: ...`; exit 1 on a FAIL. mise itself comes
# from the runner here: bootstrap.ps1's own download of it is tested by scripts/test-curl.ps1.
[Diagnostics.CodeAnalysis.SuppressMessageAttribute('PSAvoidUsingWriteHost', '', Justification = 'A check that reports to the console.')]
param(
    [Parameter(Mandatory = $true)]
    [ValidateSet('cold', 'tamper')]
    [string[]]$Case
)

Set-StrictMode -Version 2
$ErrorActionPreference = 'Stop'

$Tool = 'github:ArrushC/workstation'
$Floor = '0.1.0' # releases below it are phase 0's placeholders (scripts/ws-pin.sh)
$Src = Split-Path -Parent $PSScriptRoot
$Config = Join-Path $env:USERPROFILE '.config\mise'
$script:Fails = 0

if ($env:WS_INSTALL_CHECK_DISPOSABLE -ne '1') {
    Write-Host 'ws-install-check: refusing to run: it rewrites %USERPROFILE%\.config\mise.'
    Write-Host 'It is for throwaway runners; set WS_INSTALL_CHECK_DISPOSABLE=1 there.'
    exit 2
}

function Write-Ok([string]$Name, [string]$Detail) { Write-Host "ok ${Name}: $Detail" }
function Write-Bad([string]$Name, [string]$Detail) {
    Write-Host "FAIL ${Name}: $Detail"
    $script:Fails++
}

# Run a native command through cmd so its stderr is text, not PowerShell 5.1 error records.
# -StdoutOnly drops stderr: for a command whose stdout is a value (mise prints warnings there).
function Invoke-Mise([string]$Arguments, [switch]$StdoutOnly) {
    $redirect = '2>&1'
    if ($StdoutOnly) { $redirect = '2>nul' }
    $out = & cmd.exe /d /c "mise $Arguments $redirect"
    return [pscustomobject]@{ Code = $LASTEXITCODE; Out = (@($out) -join "`n") }
}

function Get-Pinned([string]$Dir) {
    $line = Get-Content (Join-Path $Dir 'config.toml') | Where-Object { $_.StartsWith("`"$Tool`" = ") } | Select-Object -First 1
    if ($line -and $line -match '[{ ]version = "([^"]+)"') { return $Matches[1] }
    return ''
}

function Test-Cold {
    if (Test-Path $Config) { Write-Bad 'cold' "$Config already exists: this profile is not fresh"; return }
    New-Item -ItemType Directory -Force (Split-Path -Parent $Config) | Out-Null
    Copy-Item -Recurse -Force $Src $Config
    foreach ($leftover in 'target', 'miserc.toml', 'config.local.toml') {
        $p = Join-Path $Config $leftover
        if (Test-Path $p) { Remove-Item -Recurse -Force $p }
    }
    $version = Get-Pinned $Config
    if (-not $version) { Write-Bad 'cold' "config.toml does not pin $Tool"; return }
    if ([version]$version -lt [version]$Floor) { Write-Bad 'cold' "this tree pins $version, a placeholder below ${Floor}: it must never be installed on a host"; return }

    $install = Invoke-Mise "-C `"$env:USERPROFILE`" install $Tool"
    if ($install.Code -ne 0) { Write-Bad 'cold' "mise install failed (locked = true, no miserc.toml): $($install.Out)"; return }

    $where = Invoke-Mise "-C `"$env:USERPROFILE`" where $Tool" -StdoutOnly
    if ($where.Code -ne 0) { Write-Bad 'cold' "mise where failed: $($where.Out)"; return }
    $dir = $where.Out.Trim()
    $exe = Join-Path $dir 'ws.exe'
    if (-not (Test-Path $exe)) { Write-Bad 'cold' "no ws.exe in $dir"; return }

    $line = & $exe --version
    if ($LASTEXITCODE -ne 0 -or $line -notlike "ws $version (*)") { Write-Bad 'cold' "unexpected version line: $line"; return }
    # Through cmd: under Windows PowerShell 5.1 a native command's stderr line is an error
    # record, and check-repo writes to stderr.
    $check = & cmd.exe /d /c "`"$exe`" check-repo `"$Config`" 2>&1"
    if ($LASTEXITCODE -ne 0) { Write-Bad 'cold' "the pinned ws does not accept the tree that pins it (ws check-repo): $check"; return }

    $installs = Split-Path -Parent (Split-Path -Parent $dir)
    $tools = @(Get-ChildItem -Directory $installs)
    if ($tools.Count -ne 1) { Write-Bad 'cold' "expected one tool under $installs, found: $($tools.Name -join ', ')"; return }
    $named = @(Get-ChildItem -Recurse -File $installs | Where-Object { $_.Name -like 'ws-spike*' })
    if ($named.Count -ne 0) { Write-Bad 'cold' 'the phase 0 placeholder (ws-spike) was installed'; return }

    Write-Ok 'cold' "PowerShell $($PSVersionTable.PSVersion): installed only $Tool $version; $line"
}

function Test-Tamper {
    $scratch = Join-Path ([IO.Path]::GetTempPath()) ("ws-install-check-" + [guid]::NewGuid().ToString('N'))
    $copy = Join-Path $scratch 'mise'
    New-Item -ItemType Directory -Force $scratch | Out-Null
    Copy-Item -Recurse -Force $Config $copy

    # Change the first hex digit of the windows-x64 checksum in the copy's lock.
    $lock = Join-Path $copy 'mise.lock'
    $lines = @(Get-Content $lock)
    $header = "[tools.`"$Tool`".`"platforms.windows-x64`"]"
    $inSection = $false
    $changed = $false
    for ($i = 0; $i -lt $lines.Count; $i++) {
        if ($lines[$i] -eq $header) { $inSection = $true; continue }
        if ($inSection -and $lines[$i].StartsWith('checksum = "sha256:')) {
            $digit = $lines[$i].Substring(19, 1)
            $other = '0'
            if ($digit -eq '0') { $other = '1' }
            $lines[$i] = $lines[$i].Substring(0, 19) + $other + $lines[$i].Substring(20)
            $changed = $true
            break
        }
    }
    if (-not $changed) { Write-Bad 'tamper' "could not find the tool's windows-x64 checksum in mise.lock"; return }
    [IO.File]::WriteAllLines($lock, $lines, (New-Object Text.UTF8Encoding($false)))

    $saved = @{ Config = $env:MISE_CONFIG_DIR; Data = $env:MISE_DATA_DIR; Cache = $env:MISE_CACHE_DIR }
    try {
        $env:MISE_CONFIG_DIR = $copy
        $env:MISE_DATA_DIR = Join-Path $scratch 'data'
        $env:MISE_CACHE_DIR = Join-Path $scratch 'cache'
        $install = Invoke-Mise "install $Tool"
    } finally {
        $env:MISE_CONFIG_DIR = $saved.Config
        $env:MISE_DATA_DIR = $saved.Data
        $env:MISE_CACHE_DIR = $saved.Cache
    }
    $left = @()
    $data = Join-Path $scratch 'data\installs'
    if (Test-Path $data) { $left = @(Get-ChildItem -Recurse -File $data | Where-Object { $_.Name -eq 'ws.exe' }) }

    if ($install.Code -eq 0) {
        Write-Bad 'tamper' 'the install succeeded against a wrong checksum'
    } elseif ($left.Count -ne 0) {
        Write-Bad 'tamper' 'the install failed but left the binary behind'
    } elseif ($install.Out -notmatch 'checksum|mismatch') {
        Write-Bad 'tamper' "the install failed, but not over the checksum: $($install.Out)"
    } else {
        $why = @($install.Out -split "`n" | Where-Object { $_ -match 'checksum|mismatch|sha256' }) | Select-Object -Last 1
        Write-Ok 'tamper' "refused (exit $($install.Code)): $why"
    }
    Remove-Item -Recurse -Force $scratch -ErrorAction SilentlyContinue
}

foreach ($name in $Case) {
    switch ($name) {
        'cold' { Test-Cold }
        'tamper' { Test-Tamper }
    }
}
if ($script:Fails -ne 0) { exit 1 }
# Explicit: otherwise the script's exit code is the last native command's, and the tamper
# case ends on an install that is meant to fail.
exit 0
