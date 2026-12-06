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
#   hooks   the tree's own dotfile hook tasks and activation task, run as mise runs them, with
#           the released binary `cold` installed: the pre-apply task backs up a local edit, stops
#           when the backup cannot be made or the binary is gone, and obeys WS_NO_BACKUP=1 and
#           WS_BACKED_UP=1; the post-apply task never fails; ws-activate-win puts a copy of the
#           release at %LOCALAPPDATA%\workstation\bin\ws.exe, leaves a file that is not ours
#           alone, and puts a missing copy back
#   tamper  a changed checksum in the lock makes the install fail and leave nothing
#
# Each case prints `ok <case>: ...` or `FAIL <case>: ...`; exit 1 on a FAIL. mise itself comes
# from the runner here: bootstrap.ps1's own download of it is tested by scripts/test-curl.ps1.
[Diagnostics.CodeAnalysis.SuppressMessageAttribute('PSAvoidUsingWriteHost', '', Justification = 'A check that reports to the console.')]
param(
    [Parameter(Mandatory = $true)]
    [ValidateSet('cold', 'hooks', 'tamper')]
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

function Get-Sha256([string]$Path) {
    $sha = New-Object Security.Cryptography.SHA256Managed
    try { return [BitConverter]::ToString($sha.ComputeHash([IO.File]::ReadAllBytes($Path))) } finally { $sha.Dispose() }
}

# A task as a bootstrap hook runs it, with the variables in $With set for it alone.
function Invoke-Hook([string]$Task, [hashtable]$With = @{}) {
    $saved = @{}
    foreach ($name in $With.Keys) {
        $saved[$name] = [Environment]::GetEnvironmentVariable($name)
        [Environment]::SetEnvironmentVariable($name, $With[$name])
    }
    Push-Location $env:USERPROFILE
    try { return Invoke-Mise "-C `"$env:USERPROFILE`" run --skip-tools $Task" }
    finally {
        Pop-Location
        foreach ($name in $With.Keys) { [Environment]::SetEnvironmentVariable($name, $saved[$name]) }
    }
}

function Test-Hooks {
    $version = Get-Pinned $Config
    $where = Invoke-Mise "-C `"$env:USERPROFILE`" where $Tool" -StdoutOnly
    $exe = Join-Path $where.Out.Trim() 'ws.exe'
    if ($where.Code -ne 0 -or -not (Test-Path $exe)) { Write-Bad 'hooks' 'the pinned ws is not installed: run the cold case first'; return }
    if (-not (Select-String -Path (Join-Path $Config 'config.windows.toml') -SimpleMatch '"~/.wslconfig" = { source = "dotfiles/wslconfig", mode = "copy" }' -Quiet)) {
        Write-Bad 'hooks' '~/.wslconfig is no longer a plain copy entry: pick another file for this case'; return
    }
    # As bootstrap.ps1 writes it: without it config.windows.toml, which declares the tasks, does not load.
    [IO.File]::WriteAllText((Join-Path $Config 'miserc.toml'), "env = [`"windows`"]`nauto_env = false`n", (New-Object Text.UTF8Encoding($false)))
    $edit = Join-Path $env:USERPROFILE '.wslconfig'
    $stateDir = Join-Path $env:LOCALAPPDATA 'workstation'
    $backups = Join-Path $stateDir 'dotfiles\backups'

    # The pre-apply task. A local edit with no baseline is copied aside, and the apply may go ahead.
    [IO.File]::WriteAllText($edit, "a local edit`n")
    $run = Invoke-Hook 'dotfiles-snapshot-win'
    if ($run.Code -ne 0) { Write-Bad 'hooks' "the pre-apply task failed with a local edit to back up: $($run.Out)"; return }
    $kept = @()
    if (Test-Path $backups) { $kept = @(Get-ChildItem -Recurse -File $backups | Where-Object { $_.Name -ne 'MANIFEST.tsv' -and ([IO.File]::ReadAllText($_.FullName) -eq "a local edit`n") }) }
    if ($kept.Count -eq 0) { Write-Bad 'hooks' "the local edit was not backed up under ${backups}: $($run.Out)"; return }

    # A backup that cannot be made stops it, and the edit is as it was.
    $scratch = Join-Path ([IO.Path]::GetTempPath()) ("ws-hooks-" + [guid]::NewGuid().ToString('N'))
    New-Item -ItemType Directory -Force (Join-Path $scratch 'dotfiles') | Out-Null
    [IO.File]::WriteAllText((Join-Path $scratch 'dotfiles\backups'), '')
    $run = Invoke-Hook 'dotfiles-snapshot-win' @{ WS_STATE_DIR = $scratch }
    if ($run.Code -eq 0) { Write-Bad 'hooks' "the pre-apply task passed though the backup could not be written: $($run.Out)"; return }
    if ($run.Out -notmatch 'PRE-APPLY BACKUP FAILED') { Write-Bad 'hooks' "a backup that could not be written did not say PRE-APPLY BACKUP FAILED: $($run.Out)"; return }
    if ([IO.File]::ReadAllText($edit) -ne "a local edit`n") { Write-Bad 'hooks' 'the local edit changed'; return }
    # The two stated ways past: no backup wanted, and a caller that already backed up.
    $run = Invoke-Hook 'dotfiles-snapshot-win' @{ WS_STATE_DIR = $scratch; WS_NO_BACKUP = '1' }
    if ($run.Code -ne 0) { Write-Bad 'hooks' "WS_NO_BACKUP=1 did not let the apply go ahead: $($run.Out)"; return }
    $run = Invoke-Hook 'dotfiles-snapshot-win' @{ WS_STATE_DIR = $scratch; WS_BACKED_UP = '1' }
    if ($run.Code -ne 0) { Write-Bad 'hooks' "WS_BACKED_UP=1 did not skip the snapshot: $($run.Out)"; return }

    # The pinned binary gone from its install directory: the check cannot run, so it stops.
    # The post-apply task never fails, with the binary missing or there.
    Rename-Item $exe 'ws.exe.off'
    try {
        $run = Invoke-Hook 'dotfiles-snapshot-win'
        $post = Invoke-Hook 'dotfiles-baseline-win'
    } finally { Rename-Item "$exe.off" 'ws.exe' }
    if ($run.Code -eq 0) { Write-Bad 'hooks' "the pre-apply task passed with the pinned binary missing: $($run.Out)"; return }
    if ($post.Code -ne 0) { Write-Bad 'hooks' "the post-apply task failed with the pinned binary missing: $($post.Out)"; return }
    # With the file as the repo has it (what an apply leaves), that agreement is recorded.
    Copy-Item -Force (Join-Path $Config 'dotfiles\wslconfig') $edit
    $post = Invoke-Hook 'dotfiles-baseline-win'
    if ($post.Code -ne 0) { Write-Bad 'hooks' "the post-apply task failed: $($post.Out)"; return }
    if (-not (Test-Path (Join-Path $stateDir 'dotfiles\baseline.json'))) { Write-Bad 'hooks' "the post-apply task recorded no baseline: $($post.Out)"; return }

    # Activation, from the release mise installed: a copy, the same bytes, and it runs.
    $dir = Join-Path $stateDir 'bin'
    $copy = Join-Path $dir 'ws.exe'
    if (Test-Path $copy) { Write-Bad 'hooks' "$copy exists before any activation"; return }
    # The directory is shared: other launchers live there on a real host (typer.cmd, wpy.cmd,
    # textual.cmd, from the dependency environments). They must still be there, untouched.
    New-Item -ItemType Directory -Force $dir | Out-Null
    $neighbour = Join-Path $dir 'typer.cmd'
    [IO.File]::WriteAllText($neighbour, "@echo a launcher that is not ws's`r`n")
    $run = Invoke-Hook 'ws-activate-win'
    if ($run.Code -ne 0) { Write-Bad 'hooks' "the activation task failed: $($run.Out)"; return }
    if (-not (Test-Path $copy)) { Write-Bad 'hooks' "no copy at ${copy}: $($run.Out)"; return }
    if ((Get-Sha256 $copy) -ne (Get-Sha256 $exe)) { Write-Bad 'hooks' "$copy is not the release mise installed"; return }
    $line = & $copy --version
    if ($LASTEXITCODE -ne 0 -or $line -notlike "ws $version (*)") { Write-Bad 'hooks' "the copy does not run ws ${version}: $line"; return }
    $left = @(Get-ChildItem -Force $dir | Where-Object { $_.Name -like '.ws.exe.ws-*' } | ForEach-Object { $_.Name })
    if ($left.Count -ne 0) { Write-Bad 'hooks' "a temporary file of the activation is left beside the copy: $($left -join ', ')"; return }
    $run = Invoke-Hook 'ws-activate-win'
    if ($run.Code -ne 0 -or $run.Out -notmatch 'already active') { Write-Bad 'hooks' "a second activation did not say it was already active: $($run.Out)"; return }
    # A ws.exe there that is not ours is left alone; the task says so and does not fail.
    [IO.File]::WriteAllText($copy, 'my own ws.exe')
    $run = Invoke-Hook 'ws-activate-win'
    if ($run.Code -ne 0) { Write-Bad 'hooks' "the activation task failed a bootstrap over a file that is not ours: $($run.Out)"; return }
    if ($run.Out -notmatch 'ws activate: FAILED' -or [IO.File]::ReadAllText($copy) -ne 'my own ws.exe') { Write-Bad 'hooks' "a ws.exe that is not ours was not left alone, or it was not said: $($run.Out)"; return }
    # Moved aside, the pointer is put back.
    Remove-Item -Force $copy
    $run = Invoke-Hook 'ws-activate-win'
    if ($run.Code -ne 0 -or -not (Test-Path $copy) -or (Get-Sha256 $copy) -ne (Get-Sha256 $exe)) { Write-Bad 'hooks' "a missing pointer was not put back: $($run.Out)"; return }

    if ([IO.File]::ReadAllText($neighbour) -ne "@echo a launcher that is not ws's`r`n") { Write-Bad 'hooks' "another launcher in the pointer directory was changed or removed"; return }
    $left = @(Get-ChildItem -Force $dir | Where-Object { $_.Name -like '.ws.exe.ws-*' } | ForEach-Object { $_.Name })
    if ($left.Count -ne 0) { Write-Bad 'hooks' "a temporary file of the activation is left in the pointer directory: $($left -join ', ')"; return }

    Remove-Item -Recurse -Force $scratch -ErrorAction SilentlyContinue
    Write-Ok 'hooks' "ws $version through the tree's tasks: backs up, stops on a failed backup and a missing binary, obeys WS_NO_BACKUP and WS_BACKED_UP; baseline recorded; the pointer is a copy of mise's install, a foreign file left alone, a missing copy put back, another launcher beside it untouched"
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
        'hooks' { Test-Hooks }
        'tamper' { Test-Tamper }
    }
}
if ($script:Fails -ne 0) { exit 1 }
# Explicit: otherwise the script's exit code is the last native command's, and the tamper
# case ends on an install that is meant to fail.
exit 0
