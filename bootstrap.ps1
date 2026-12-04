# =============================================================================
# bootstrap.ps1 -- workstation setup (Windows), per-user, no admin. It checks
# for git and curl.exe (it never installs Git), installs the sha256-pinned mise,
# clones this repo, writes miserc.toml (windows) and runs `mise bootstrap
# --only dotfiles,tools` (the dotfiles and every CLI tool), then `mise bootstrap
# --only packages` (config.windows.toml's winget GUI apps), then the steps under
# RUN SEQUENCE. Only the start runs on Windows PowerShell 5.1 (the one every Windows has):
# the clone, mise, and mise's pinned PowerShell 7, which then runs the checkout's copy of
# this script for everything else (Install-Pwsh). The one admin step: SSHFS-Win raises UAC (two prompts on a host
# without WinFsp); declining it, or -SkipElevated, skips only that app.
# Run it as README.md's Windows setup shows. $env:GITHUB_TOKEN is optional (mise
# uses it to lift GitHub's API rate limit). Health: mise doctor, mise
# bootstrap status, mise dot status, mise bootstrap packages status.
# =============================================================================

[CmdletBinding()]
param(
    [string]$RepoPath = (Join-Path $env:USERPROFILE ".config\mise"),
    [switch]$MaintenanceOnly,  # refresh user integrations after ws update; no clone or package install
    [switch]$SkipKeyGen,       # skip the SSH-key generation prompt
    [switch]$SkipToolInstall,  # skip mise, the mise tools, the winget GUI apps, the Python env + Claude Code
    [switch]$SkipDotfiles,     # clone + install tools but don't apply dotfiles yet
    [switch]$SkipBurntToast,   # skip the BurntToast PSGallery module install
    [switch]$SkipNerdFonts,    # skip the Nerd Font install
    [switch]$SkipElevated,     # skip SSHFS-Win/WinFsp (the one UAC prompt)
    [switch]$Reinstall,        # wipe the cloned repo, then re-bootstrap (prompts unless -Yes)
    [switch]$Yes               # skip confirmation prompts (-Reinstall)
)

Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"

# Windows PowerShell 5.1 inherits pwsh 7's PSModulePath when its parent isn't PowerShell
# (pwsh -> mise -> powershell: every post-tools task under a `wsu` typed in pwsh 7; also
# anything started from WSL). pwsh's modules then come first and 5.1 can't load its own
# (Get-FileHash "is not recognized"). Reset it to the machine value;
# check_ps_module_path holds this.
if ($PSVersionTable.PSEdition -ne 'Core') {
    $env:PSModulePath = [Environment]::GetEnvironmentVariable('PSModulePath', 'Machine')
}

# =============================================================================
# CONSTANTS
# =============================================================================

$DotfilesRepo = "https://github.com/ArrushC/workstation.git"
$SshKey       = "$env:USERPROFILE\.ssh\id_ed25519"

# mise\bin (the pinned mise) and bin (python-env launchers) go on the User PATH.
$WsRoot   = Join-Path $env:LOCALAPPDATA "workstation"
$WsBin    = Join-Path $WsRoot "bin"
$WsMise   = Join-Path $WsRoot "mise"
$WsStamps = Join-Path $WsRoot "stamps"

# The one pin here: edit with MISE_VERSION (bootstrap.sh), min_version (config.toml) and CI's mise-action `version:` (check_pins).
$MiseVersion = "2026.12.0"
$MiseSha256  = "d944e6a35c05c52426b4461621acc181a97c92e48630d4e15f6c8364d1e85eb5"
$MiseUrl     = "https://github.com/jdx/mise/releases/download/v$MiseVersion/mise-v$MiseVersion-windows-x64.zip"
$MiseShims   = Join-Path $env:LOCALAPPDATA "mise\shims"

# =============================================================================
# HELPERS: output, HTTP, PATH
# =============================================================================

$Esc    = [char]27
$Bold   = "$Esc" + "[1m"
$Reset  = "$Esc" + "[0m"
$Red    = "$Esc" + "[0;31m"
$Green  = "$Esc" + "[0;32m"
$Yellow = "$Esc" + "[1;33m"
$Blue   = "$Esc" + "[0;34m"

function Write-Log    { param($msg) Write-Host "${Blue}==>${Reset} ${Bold}$msg${Reset}" }
function Write-Ok     { param($msg) Write-Host "${Green} ✓${Reset} $msg" }
function Write-Warn   { param($msg) Write-Host "${Yellow} !${Reset} $msg" }
function Write-Fail   { param($msg) Write-Host "${Red} ✗${Reset} $msg"; exit 1 }

# Runs $Block with $ErrorActionPreference = 'Continue', local to this call so the
# caller's 'Stop' stands: PS 5.1 can turn a native command's stderr into an error
# record, which 'Stop' makes terminating. Output and $LASTEXITCODE pass through, a
# command that can't start still throws, and variables $Block sets stay inside it.
function Invoke-Native {
    param([scriptblock]$Block)
    $ErrorActionPreference = 'Continue'
    & $Block
}

# UTF-8 without a BOM (5.1's Set-Content -Encoding UTF8 writes one).
function Write-Utf8NoBom {
    param([string]$Path, [string]$Text)
    [System.IO.File]::WriteAllText($Path, $Text, [System.Text.UTF8Encoding]::new($false))
}

# Self-contained: bootstrap also runs from a downloaded copy, before the repo exists.
function Invoke-CurlRequest {
    [CmdletBinding()]
    param(
        [Parameter(Mandatory = $true)][string]$Uri,
        [hashtable]$Headers = @{},
        [string]$OutFile
    )

    # PATH can hold several (System32, Git's mingw64\bin): take the one a bare `curl.exe` runs.
    $curl = Get-Command curl.exe -CommandType Application -ErrorAction SilentlyContinue | Select-Object -First 1
    if (-not $curl) {
        throw 'curl.exe is required on PATH. Restore the Windows system curl or install it from https://curl.se/windows/ and reopen your shell.'
    }

    $tempFile = [System.IO.Path]::GetTempFileName()
    $headerFile = $null
    try {
        # --speed-limit/--speed-time: a stalled transfer aborts (exit 28, retried) instead of hanging.
        $curlArgs = @('--disable', '--fail', '--silent', '--show-error', '--location',
            '--retry', '3', '--retry-delay', '2', '--connect-timeout', '30',
            '--speed-limit', '1', '--speed-time', '60',
            '--output', $tempFile)
        if ($Headers.Count -gt 0) {
            # A file, never argv (process auditing shows a PAT); no BOM, or curl sends it in the first header.
            $headerFile = [System.IO.Path]::GetTempFileName()
            $headerLines = @(foreach ($key in $Headers.Keys) { '{0}: {1}' -f $key, $Headers[$key] })
            [System.IO.File]::WriteAllLines($headerFile, [string[]]$headerLines, [System.Text.UTF8Encoding]::new($false))
            $curlArgs += @('--header', "@$headerFile")
        }
        $curlArgs += @('--url', $Uri)
        # PS 5.1 can turn native stderr into errors and PS 7 can throw on exit codes: handle both here.
        $ErrorActionPreference = 'Continue'
        $PSNativeCommandUseErrorActionPreference = $false
        $curlOutput = & $curl.Source @curlArgs 2>&1
        $curlExitCode = $LASTEXITCODE
        if ($curlExitCode -ne 0) {
            # --silent --show-error leaves only curl's own diagnostic on stderr.
            $detail = ((@($curlOutput) | ForEach-Object { "$_".Trim() }) -join ' ').Trim()
            throw "curl.exe request failed (exit $curlExitCode): $Uri [$detail]"
        }
        if ($OutFile) {
            Move-Item -LiteralPath $tempFile -Destination $OutFile -Force -ErrorAction Stop
        } else {
            [System.IO.File]::ReadAllText($tempFile, [System.Text.Encoding]::UTF8)
        }
    } finally {
        Remove-Item -LiteralPath $tempFile -Force -ErrorAction SilentlyContinue
        if ($headerFile) { Remove-Item -LiteralPath $headerFile -Force -ErrorAction SilentlyContinue }
    }
}

function Update-SessionPath {
    # The session keeps its own PATH copy; rebuild it so new User PATH entries resolve now.
    $env:PATH = [System.Environment]::GetEnvironmentVariable("PATH", "Machine") + ";" +
                [System.Environment]::GetEnvironmentVariable("PATH", "User")
}

function Add-ToUserPath {
    param([string]$Dir)

    $userPath = [Environment]::GetEnvironmentVariable("PATH", "User")
    if (-not $userPath) { $userPath = "" }

    $present = $userPath.Split(';', [StringSplitOptions]::RemoveEmptyEntries) |
        Where-Object { $_.TrimEnd('\') -ieq $Dir.TrimEnd('\') }
    if (-not $present) {
        $base = $userPath.TrimEnd(';')
        $newPath = if ($base) { "$base;$Dir" } else { $Dir }
        [Environment]::SetEnvironmentVariable("PATH", $newPath, "User")
        Write-Ok "Added $Dir to User PATH"
    }

    # Always refresh the in-session PATH so later steps + spawned procs resolve.
    $inSession = ($env:PATH).Split(';', [StringSplitOptions]::RemoveEmptyEntries) |
        Where-Object { $_.TrimEnd('\') -ieq $Dir.TrimEnd('\') }
    if (-not $inSession) {
        $env:PATH = "$(($env:PATH).TrimEnd(';'));$Dir"
    }
}

# =============================================================================
# PREFLIGHT, MISE, GUI APPS
# =============================================================================

function Invoke-Reinstall {
    Write-Log "Reinstall mode — wipe + re-bootstrap"
    Write-Host ""
    Write-Host "  Will REMOVE:"
    Write-Host "    - $RepoPath  (cloned workstation repo)"
    Write-Host ""
    Write-Host "  Will NOT remove (leaving for re-bootstrap to no-op over):"
    Write-Host "    - mise under $WsRoot and its tools (re-bootstrap detects + skips them)"
    Write-Host "    - Deployed dotfiles in `$HOME / `$env:APPDATA (the mise dotfiles+tools bootstrap will re-apply)"
    Write-Host "    - SSH keys"
    Write-Host ""
    Write-Host "  For a deeper uninstall (remove mise too), do that manually first:"
    Write-Host "    Remove-Item -Recurse -Force '$WsRoot'   # mise re-downloads next run"
    Write-Host ""

    # A script inside $RepoPath would delete itself; README.md's download runs a copy in %TEMP%.
    if ($PSCommandPath -and $PSCommandPath.StartsWith($RepoPath, [StringComparison]::OrdinalIgnoreCase)) {
        Write-Fail @"
Refusing to reinstall — the running script is inside $RepoPath, which would
be deleted, leaving this invocation orphaned. Run a copy from outside it
(README.md's two-line download does this, with -Reinstall on its second line):

  Copy-Item $PSCommandPath `$env:TEMP\bootstrap.ps1
  powershell -NoProfile -ExecutionPolicy Bypass -File `$env:TEMP\bootstrap.ps1 -Reinstall
"@
    }

    if (-not $Yes) {
        $ans = Read-Host "  Proceed? [y/N]"
        if ($ans -notmatch '^[Yy]') {
            Write-Warn "Aborted."
            exit 0
        }
    }

    if (Test-Path $RepoPath) {
        Write-Log "Removing $RepoPath..."
        Remove-Item -Recurse -Force $RepoPath
        Write-Ok "Repo removed"
    } else {
        Write-Log "$RepoPath not present — nothing to remove"
    }

    Write-Host ""
    Write-Log "Wipe complete — continuing with fresh bootstrap..."
    Write-Host ""
}

function Invoke-Preflight {
    Write-Log "Checking prerequisites..."
    $curlCmd = Get-Command curl.exe -CommandType Application -ErrorAction SilentlyContinue | Select-Object -First 1
    if (-not $curlCmd) {
        Write-Fail 'curl.exe is required on PATH. Restore the Windows system curl or install it from https://curl.se/windows/ and reopen your shell.'
    }
    Write-Ok "curl.exe found ($($curlCmd.Source))"

    if (-not (Get-Command git -ErrorAction SilentlyContinue)) {
        Write-Fail @"
Git is required but isn't on PATH.

Install Git for Windows (an admin-free per-user install is available), then
re-run this script:
  https://git-scm.com/download/win
or:  winget install Git.Git

This script does NOT install Git for you.
"@
    }
    Write-Ok "git found ($((Get-Command git).Source))"

    if ($SkipToolInstall -and -not $SkipDotfiles -and -not (Get-Command mise -ErrorAction SilentlyContinue)) {
        Write-Fail @"
-SkipToolInstall was passed but mise isn't on PATH and the dotfiles+tools
bootstrap step will run. Either drop -SkipToolInstall (so the script installs
mise), pass -SkipDotfiles (skip the dotfiles+tools bootstrap), or install mise
yourself first.
"@
    }

    if (-not (Get-Command ssh-keygen -ErrorAction SilentlyContinue)) {
        Write-Warn "ssh-keygen not on PATH — install OpenSSH client to enable the SSH-key step:"
        Write-Warn "  Add-WindowsCapability -Online -Name OpenSSH.Client~~~~0.0.1.0"
    }

    Write-Ok "Prerequisites OK"
}

# An update renames bin\mise.exe and mise-shim.exe to *.old (a later run removes them): every shim
# (WT's Nushell too) runs mise.exe, and Windows can rename a running image but not delete or overwrite it.
function Install-Mise {
    $binDir  = Join-Path $WsMise "bin"
    $miseExe = Join-Path $binDir "mise.exe"
    $stamp   = Join-Path $WsStamps "mise.$MiseVersion.stamp"
    Get-ChildItem -Path $binDir -Filter "*.old" -File -ErrorAction SilentlyContinue |
        Remove-Item -Force -ErrorAction SilentlyContinue
    if ((Test-Path $stamp) -and (Test-Path $miseExe)) {
        Add-ToUserPath $binDir
        Write-Ok "mise $MiseVersion already installed"
        return
    }
    Write-Log "Installing mise $MiseVersion..."
    $zip = Join-Path $env:TEMP "ws-mise-$MiseVersion.zip"
    $tmp = Join-Path $env:TEMP "ws-mise-$MiseVersion"
    $moved = New-Object System.Collections.Generic.List[object]
    $shaMismatch = $false
    try {
        try {
            Invoke-CurlRequest -Uri $MiseUrl -OutFile $zip
            $actual = (Get-FileHash -Algorithm SHA256 -LiteralPath $zip).Hash.ToLower()
            if ($actual -ne $MiseSha256) { $shaMismatch = $true; throw "sha256 mismatch: got $actual, pinned $MiseSha256" }
        } catch {
            # An older mise keeps the host working; only a host with none stops.
            if (Test-Path $miseExe) {
                Add-ToUserPath $binDir
                Write-Warn "mise $MiseVersion not installed ($($_.Exception.Message)) -- continuing on the installed mise, but config.toml's min_version may need $MiseVersion, so the mise steps below may refuse until a re-run of .\bootstrap.ps1 installs it"
                return
            }
            if ($shaMismatch) { Write-Fail "mise $MiseVersion download did not match the pinned checksum ($($_.Exception.Message)) and no mise is installed -- re-run .\bootstrap.ps1; if it persists, `$MiseSha256 in bootstrap.ps1 is wrong for `$MiseVersion" }
            Write-Fail "mise $MiseVersion download failed ($($_.Exception.Message)) and no mise is installed -- check network access to github.com, then re-run .\bootstrap.ps1"
        }
        if (Test-Path $tmp) { Remove-Item -Recurse -Force $tmp }
        Expand-Archive -LiteralPath $zip -DestinationPath $tmp -Force
        $top = @(Get-ChildItem -Path $tmp)
        $src = if (($top.Count -eq 1) -and $top[0].PSIsContainer) { $top[0].FullName } else { $tmp }
        try {
            foreach ($name in @("mise.exe", "mise-shim.exe")) {
                $exe = Join-Path $binDir $name
                if (Test-Path -LiteralPath $exe) {
                    $old = Join-Path $binDir "$name.$([guid]::NewGuid().ToString('N')).old"
                    Move-Item -LiteralPath $exe -Destination $old
                    $moved.Add(@{ From = $exe; To = $old })
                }
            }
            New-Item -ItemType Directory -Force -Path $WsMise | Out-Null
            Copy-Item -Path (Join-Path $src '*') -Destination $WsMise -Recurse -Force
        } catch {
            # Put the old exes back so the host keeps a working mise.
            foreach ($m in $moved) {
                if (-not (Test-Path -LiteralPath $m.From)) { Move-Item -LiteralPath $m.To -Destination $m.From -ErrorAction SilentlyContinue }
            }
            Write-Fail "Could not update mise in $WsMise ($($_.Exception.Message)) -- close Nushell tabs and editors started through mise shims, then re-run .\bootstrap.ps1 from a Windows PowerShell window"
        }
        Add-ToUserPath $binDir
        New-Item -ItemType File -Force -Path $stamp | Out-Null
        Write-Ok "mise $MiseVersion installed to $WsMise"
    } finally {
        Remove-Item $zip -Force -ErrorAction SilentlyContinue
        Remove-Item $tmp -Recurse -Force -ErrorAction SilentlyContinue
    }
}

# Path-independent, and a Control-Panel uninstall removes the key, so the next run reinstalls.
function Test-InstallerPresent {
    param([string]$DisplayName)
    $roots = @(
        "HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\*",
        "HKLM:\Software\Microsoft\Windows\CurrentVersion\Uninstall\*",
        "HKLM:\Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall\*"
    )
    foreach ($root in $roots) {
        $hit = Get-ItemProperty -Path $root -ErrorAction SilentlyContinue |
               Where-Object { $_.PSObject.Properties['DisplayName'] -and $_.DisplayName -like $DisplayName }
        if ($hit) { return $true }
    }
    return $false
}

# Appx (no Uninstall key); wt.exe on PATH also counts (a non-Store install, or no Appx module).
function Test-WindowsTerminalPresent {
    $pkg = $null
    try { $pkg = Get-AppxPackage -Name Microsoft.WindowsTerminal -ErrorAction SilentlyContinue } catch { $pkg = $null }
    return ([bool]$pkg -or [bool](Get-Command wt.exe -ErrorAction SilentlyContinue))
}

# The GUI apps are config.windows.toml's [bootstrap.packages] (winget), installed by
# `mise bootstrap --only packages` once the dotfiles phase has deployed winget's
# settings.json (prefer per-user installers). mise installs silently, so SSHFS-Win,
# whose WinFsp MSI must raise UAC, is Install-SshfsWin's. Best-effort: a failure
# warns and the bootstrap goes on.
function Install-WingetApps {
    if ($SkipToolInstall) { Write-Log "GUI apps skipped (-SkipToolInstall)"; return }
    if (-not (Get-Command winget -ErrorAction SilentlyContinue)) {
        Write-Warn "winget not found — GUI apps skipped (install App Installer from the Microsoft Store, then re-run)"
        return
    }
    if (-not (Get-Command mise -ErrorAction SilentlyContinue)) {
        Write-Warn "mise not on PATH — the GUI apps in config.windows.toml were skipped (open a new shell and re-run .\bootstrap.ps1)"
    } else {
        Write-Log "Installing missing GUI apps (mise bootstrap --only packages: config.windows.toml's winget list)..."
        try {
            Invoke-Native { & mise -C $env:USERPROFILE bootstrap --only packages --yes }
            $code = $LASTEXITCODE
            $why = "exited $code"
        } catch {
            $code = -1
            $why = "could not start ($($_.Exception.Message))"
        }
        if ($code -eq 0) { Write-Ok "GUI apps installed or present ('mise bootstrap packages status' lists them)" }
        else { Write-Warn "mise bootstrap --only packages $why (output above) — retry: mise bootstrap packages apply --manager winget" }
    }
    Install-SshfsWin
}

# The one UAC install, from winget (sha256-checked). No --silent: it would run the
# MSI in-process at UI level None, where UAC can't appear (MSI error 1925). Only
# "no installed package found" (0x8A150014) from `winget list` installs, so a
# broken winget never raises a surprise prompt.
function Install-SshfsWin {
    $id = "SSHFS-Win.SSHFS-Win"
    if ($SkipElevated) { Write-Log "SSHFS-Win skipped (-SkipElevated)"; return }
    try {
        Invoke-Native { & winget list --id $id --exact --disable-interactivity --accept-source-agreements *> $null }
        $listHex = '0x{0:X8}' -f [int]$LASTEXITCODE
    } catch {
        $listHex = "error: $($_.Exception.Message)"
    }
    if ($listHex -eq '0x00000000') { Write-Ok "SSHFS-Win present"; return }
    if ($listHex -ne '0x8A150014') {
        Write-Warn "SSHFS-Win: could not check it (winget list $listHex) — not installing; check with: winget list --id $id"
        return
    }
    Write-Warn "SSHFS-Win installs machine-wide — expect a UAC prompt; a host without WinFsp sees two, one for WinFsp and one for SSHFS-Win (skip with -SkipElevated)"
    try {
        Invoke-Native { & winget install --id $id --exact --scope machine --disable-interactivity --accept-package-agreements --accept-source-agreements }
        $code = $LASTEXITCODE
        $why = "winget exited " + ('0x{0:X8}' -f [int]$code)
    } catch {
        $code = -1
        $why = "winget could not start ($($_.Exception.Message))"
    }
    # UPDATE_NOT_APPLICABLE, PACKAGE_ALREADY_INSTALLED, INSTALL_ALREADY_INSTALLED.
    if ($code -eq 0) { Write-Ok "SSHFS-Win installed" }
    elseif (@("0x8A15002B", "0x8A150061", "0x8A15010D") -contains ('0x{0:X8}' -f [int]$code)) { Write-Ok "SSHFS-Win present (winget)" }
    else { Write-Warn "SSHFS-Win: $why — install it later with: winget install --id $id" }
}

function Invoke-ToolInstall {
    if ($SkipToolInstall) {
        Write-Log "Tool install skipped (-SkipToolInstall) — no mise install, mise tools, GUI apps, Python env or Claude Code"
        return
    }

    foreach ($d in @($WsRoot, $WsBin, $WsStamps)) {
        if (-not (Test-Path $d)) { New-Item -ItemType Directory -Force -Path $d | Out-Null }
    }

    Install-Mise
    Add-ToUserPath $WsBin   # python-env's wpy/textual/typer launchers

    Update-SessionPath

    foreach ($app in @(@{ Cmd = 'code'; Name = 'VSCode' })) {
        if (-not (Get-Command $app.Cmd -ErrorAction SilentlyContinue)) {
            Write-Warn "$($app.Name) not on PATH — install it yourself when you want it; its dotfiles still deploy."
        }
    }
}

# pwsh.exe to run the rest on: mise's pinned PowerShell 7 (config.toml), installed here when
# it is missing, by its real path (an older mise than min_version refuses through every
# shim). -SkipToolInstall, or a failed install, falls back to a pwsh on PATH. $null: none.
function Install-Pwsh {
    if (-not $SkipToolInstall) {
        foreach ($d in @($WsRoot, $WsBin, $WsStamps)) {
            if (-not (Test-Path $d)) { New-Item -ItemType Directory -Force -Path $d | Out-Null }
        }
        Install-Mise
        Update-SessionPath
        Initialize-MiseEnv
        $exe = Get-MiseToolExe -Tool 'powershell' -Exe 'pwsh.exe'
        if (-not $exe -and (Get-Command mise -ErrorAction SilentlyContinue)) {
            Write-Log "Installing PowerShell 7 (mise's pin; the rest of the bootstrap runs on it)..."
            Invoke-Native { & mise -C $env:USERPROFILE install powershell 2>&1 | ForEach-Object { Write-Host "  $_" } }
            $exe = Get-MiseToolExe -Tool 'powershell' -Exe 'pwsh.exe'
        }
        if ($exe) { return $exe }
    }
    $onPath = Get-Command pwsh -CommandType Application -ErrorAction SilentlyContinue | Select-Object -First 1
    if ($onPath) { return $onPath.Source }
    return $null
}

# The PowerShell 7 that takes over from Windows PowerShell after the clone; $null when this
# already is PowerShell 7. With -Install it installs mise's when missing and stops the
# bootstrap if there is still none; without, it only looks (mise's, then PATH).
function Get-HandoverShell {
    param([switch]$Install)
    if ($PSVersionTable.PSEdition -eq 'Core') { return $null }
    if ($Install) {
        $pwsh = Install-Pwsh
        if (-not $pwsh) {
            Write-Fail "PowerShell 7 is needed for the rest of the bootstrap and mise could not install it (see above; a network or GitHub rate-limit failure usually passes on a re-run of .\bootstrap.ps1). Or install it yourself (winget install Microsoft.PowerShell) and re-run."
        }
        return $pwsh
    }
    $exe = Get-MiseToolExe -Tool 'powershell' -Exe 'pwsh.exe'
    if ($exe) { return $exe }
    $onPath = Get-Command pwsh -CommandType Application -ErrorAction SilentlyContinue | Select-Object -First 1
    if ($onPath) { return $onPath.Source }
    return $null
}

# The switches and values in $Bound as an argument list for `pwsh -File`.
function ConvertTo-ArgumentList {
    param([System.Collections.IDictionary]$Bound)
    foreach ($k in $Bound.Keys) {
        $v = $Bound[$k]
        if ($v -is [switch] -or $v -is [bool]) { if ([bool]$v) { "-$k" } } else { "-$k"; "$v" }
    }
}

# =============================================================================
# REPO & MISE
# =============================================================================

function Invoke-CloneRepo {
    if (-not (Test-Path "$RepoPath\.git")) {
        Write-Log "Cloning workstation repo into $RepoPath..."
        $parent = Split-Path $RepoPath -Parent
        if (-not (Test-Path $parent)) {
            New-Item -ItemType Directory -Force -Path $parent | Out-Null
        }
        git clone $DotfilesRepo $RepoPath
        if ($LASTEXITCODE -ne 0) {
            Write-Fail "Clone failed. Check network access to github.com."
        }
        Write-Ok "Repo cloned"
    } else {
        Write-Log "Repo already at $RepoPath — pulling latest..."
        # --prune drops the origin/* branches GitHub no longer has (a merged PR's).
        git -C $RepoPath pull --ff-only --prune
        if ($LASTEXITCODE -ne 0) {
            Write-Warn "Could not fast-forward — continuing with current state"
        } else {
            Write-Ok "Repo up to date"
        }
    }
}

# Written after a host's first dotfiles apply, which alone passes --force-dotfiles.
$FirstApplyMarker = Join-Path $WsRoot "dotfiles-first-apply-done"

# miserc.toml (git-ignored) holds the token set, `windows` (scripts/lib/mise-env.sh writes
# `linux`). An exported MISE_ENV would override it, so this session's is removed.
function Initialize-MiseEnv {
    $rc = Join-Path $RepoPath "miserc.toml"
    $body = "# Written by bootstrap.ps1.`nenv = [`"windows`"]`nauto_env = false`n"
    Write-Utf8NoBom $rc $body
    Remove-Item Env:MISE_ENV -ErrorAction SilentlyContinue
}

function Set-ConfigLocalVar {
    param([Parameter(Mandatory)][string]$Path, [Parameter(Mandatory)][string]$Key, [Parameter(Mandatory)][AllowEmptyString()][string]$Value)
    $escaped = $Value -replace '\\', '\\' -replace '"', '\"'
    $line = "$Key = `"$escaped`""
    # @() keeps an empty or one-line file an array; a bare if-expression
    # unrolls to $null or a string, and .Count on those throws under StrictMode.
    $lines = @(if (Test-Path -LiteralPath $Path) { [System.IO.File]::ReadAllText($Path) -split "`r?`n" })
    if ($lines.Count -gt 0 -and $lines[-1] -eq '') {
        # PowerShell's 0..-1 counts down, so a one-element array needs its own case.
        $lines = @(if ($lines.Count -gt 1) { $lines[0..($lines.Count - 2)] })
    }
    $out = New-Object System.Collections.Generic.List[string]
    $inVars = $false; $seen = $false; $done = $false
    # Same tolerance as bootstrap.sh's config_set: a spaced or commented
    # [vars] header and indented keys; any other [ header leaves the table.
    $keyPattern = '^\s*' + [regex]::Escape($Key) + '\s*='
    foreach ($l in $lines) {
        if ($l -match '^\s*\[') {
            if ($inVars -and -not $done) { $out.Add($line); $done = $true }
            $inVars = $l -match '^\s*\[\s*vars\s*\]\s*(#.*)?$'; if ($inVars) { $seen = $true }
            $out.Add($l); continue
        }
        if ($inVars -and $l -match $keyPattern) {
            if (-not $done) { $out.Add($line); $done = $true }
            continue
        }
        $out.Add($l)
    }
    if (-not $done) { if (-not $seen) { $out.Add('[vars]') }; $out.Add($line) }
    $dir = Split-Path $Path -Parent
    if (-not (Test-Path $dir)) { New-Item -ItemType Directory -Force -Path $dir | Out-Null }
    Write-Utf8NoBom $Path (($out -join "`n") + "`n")
}

# Name/email are asked once; a non-interactive run leaves them to the user.
function Invoke-EnsureConfigLocal {
    $target = Join-Path $RepoPath "config.local.toml"
    $text = if (Test-Path -LiteralPath $target) { [System.IO.File]::ReadAllText($target) } else { '' }
    $hasName = $text -match '(?m)^[ \t]*name[ \t]*='
    $hasEmail = $text -match '(?m)^[ \t]*email[ \t]*='
    if ($hasName -and $hasEmail) {
        Write-Ok "config.local.toml ready ($target)"
        return
    }
    if ($SkipToolInstall -or [Console]::IsInputRedirected) {
        Write-Warn "No interactive console — add [vars] name / email to $target for git commits."
        return
    }
    Write-Log "First-time setup -- name/email for git commits and the SSH config comment..."
    # An empty answer writes nothing (like bootstrap.sh), so the next run asks again.
    if (-not $hasName) { $answer = Read-Host "  Name"; if ($answer) { Set-ConfigLocalVar -Path $target -Key 'name' -Value $answer; $hasName = $true } }
    if (-not $hasEmail) { $answer = Read-Host "  Email"; if ($answer) { Set-ConfigLocalVar -Path $target -Key 'email' -Value $answer; $hasEmail = $true } }
    if ($hasName -and $hasEmail) {
        Write-Ok "name/email saved to $target"
    } else {
        Write-Warn "name/email incomplete -- add them to $target ([vars] name / email) for git commits; the next run asks again."
    }
}

function Invoke-WslConfigReminder {
    # .wslconfig takes effect only after `wsl --shutdown`, so remind only when the
    # repo source changed: the stamp is named by its hash (mise has no run_onchange_).
    $source = Join-Path $RepoPath "dotfiles\wslconfig"
    if (-not (Test-Path -LiteralPath $source)) { return }

    $hash  = (Get-FileHash -Algorithm SHA256 -LiteralPath $source).Hash.Substring(0, 8).ToLower()
    $stamp = Join-Path $WsStamps "wslconfig.$hash.stamp"
    if (Test-Path -LiteralPath $stamp) { return }

    if (-not (Test-Path $WsStamps)) { New-Item -ItemType Directory -Force -Path $WsStamps | Out-Null }
    Get-ChildItem -Path $WsStamps -Filter "wslconfig.*.stamp" -ErrorAction SilentlyContinue | Remove-Item -Force -ErrorAction SilentlyContinue
    New-Item -ItemType File -Force -Path $stamp | Out-Null

    Write-Host ""
    Write-Warn ".wslconfig changed -- run 'wsl --shutdown' from a Windows terminal"
    Write-Warn "for the new WSL2 settings to take effect (restarts all distros)."
}

# Room for the tools before `mise bootstrap` installs any, as scripts/lib/mise-install.sh
# checks on Linux: a disk that fills mid-install leaves tools half-extracted that mise
# still counts as installed. The budget is what a fresh Windows install writes, as
# measured by .github/workflows/disk-budget.yml into disk-budget.toml; less the installed
# versions the config still asks for, plus 1 GB of headroom. A superseded version doesn't
# count (an update installs its replacement beside it); when mise can't list them, all of
# `installs` counts. Short of room, the superseded versions of ordinary tools go first
# (Remove-SupersededTools), never the runtimes; with room nothing is pruned.
# Nothing to install needs no room (the budget counts caches that `installs` doesn't).
# $env:WORKSTATION_SKIP_DISK_CHECK = '1' goes ahead anyway; a missing budget or an
# unreadable drive skips it.
function Assert-ToolsDiskSpace {
    # Exit 1 when something would install (or mise fails), which keeps the check.
    Invoke-Native { & mise -C $env:USERPROFILE install --dry-run-code *> $null }
    if ($LASTEXITCODE -eq 0) { return }
    $budgetFile = Join-Path $RepoPath 'disk-budget.toml'
    $line = if (Test-Path -LiteralPath $budgetFile) { Select-String -LiteralPath $budgetFile -Pattern '^windows *= *(\d+) *$' | Select-Object -First 1 }
    if (-not $line) {
        Write-Warn "disk check skipped: no windows figure in $budgetFile"
        return
    }
    $budgetMB = [int]$line.Matches[0].Groups[1].Value
    $data = if ($env:MISE_DATA_DIR) { $env:MISE_DATA_DIR } else { Join-Path $env:LOCALAPPDATA 'mise' }
    $needMB = Get-ToolsNeedMB $budgetMB $data
    $freeMB = Get-FreeSpaceMB $data
    if (($null -eq $freeMB) -or ($freeMB -ge $needMB)) { return }
    if (($env:WORKSTATION_SKIP_DISK_CHECK -ne '1') -and (Remove-SupersededTools)) {
        $needMB = Get-ToolsNeedMB $budgetMB $data
        $freeMB = Get-FreeSpaceMB $data
        if (($null -eq $freeMB) -or ($freeMB -ge $needMB)) { return }
    }
    $msg = '{0:N1} GB free on the drive holding {1}, about {2:N1} GB needed' -f ($freeMB / 1024), $data, ($needMB / 1024)
    if ($env:WORKSTATION_SKIP_DISK_CHECK -eq '1') {
        Write-Warn "Low disk space for the mise tools: $msg; WORKSTATION_SKIP_DISK_CHECK=1, so going ahead"
        return
    }
    Write-Fail "Not enough disk space for the mise tools: $msg. Nothing was installed. Free some space (Settings > System > Storage), then re-run; `$env:WORKSTATION_SKIP_DISK_CHECK = '1' skips this check. Caches that are safe to clear (they are rebuilt on demand): mise cache clear; uv cache clean; go clean -cache."
}

# The budget less what the current versions already hold, plus 1 GB. When every missing
# tool has an earlier install on this host (a pin bump, or a mise that renamed its install
# directory), twice what those held plus the 1 GB, if that is less: the budget figure asks
# a host short of a few small tools for several GB.
function Get-ToolsNeedMB {
    param([int]$BudgetMB, [string]$Data)
    $usedMB = Get-CurrentToolsMB
    if ($null -eq $usedMB) { $usedMB = Get-DirSizeMB (Join-Path $Data 'installs') }
    $needMB = [math]::Max($BudgetMB - $usedMB, 0) + 1024
    $knownMB = Get-MissingToolsMB
    if ($null -ne $knownMB) { $needMB = [math]::Min($needMB, $knownMB * 2 + 1024) }
    $needMB
}

# MB the missing tools held in their largest earlier install; $null when nothing is listed
# as missing or one of them has no earlier install to measure.
function Get-MissingToolsMB {
    $tools = Get-MiseToolList '--missing'
    if ($null -eq $tools) { return $null }
    $mb = 0; $n = 0
    foreach ($tool in $tools.PSObject.Properties) {
        foreach ($v in @($tool.Value)) {
            $path = $v.PSObject.Properties['install_path']
            if (-not $path -or -not $path.Value) { continue }
            $dir = Split-Path -Parent $path.Value
            $biggest = 0
            if (Test-Path -LiteralPath $dir) {
                # Real version folders only: mise's `latest` and prefix entries are links.
                foreach ($d in @(Get-ChildItem -LiteralPath $dir -Directory -Force -ErrorAction SilentlyContinue | Where-Object { -not ($_.Attributes -band [IO.FileAttributes]::ReparsePoint) })) {
                    $size = Get-DirSizeMB $d.FullName
                    if ($size -gt $biggest) { $biggest = $size }
                }
            }
            if ($biggest -le 0) { return $null }
            $mb += $biggest; $n++
        }
    }
    if ($n -eq 0) { return $null }
    $mb
}

# mise's `ls --json` (tool -> versions) for one filter flag; $null when mise can't say.
function Get-MiseToolList {
    param([string]$Flag)
    $out = Invoke-Native { & mise -C $env:USERPROFILE ls $Flag --json 2> $null }
    if (($LASTEXITCODE -ne 0) -or (-not $out)) { return $null }
    try { (@($out) -join "`n") | ConvertFrom-Json } catch { $null }
}

# MB held by the installed versions the config asks for (mise's `active`); $null when
# mise can't list them.
function Get-CurrentToolsMB {
    $tools = Get-MiseToolList '--installed'
    if ($null -eq $tools) { return $null }
    $mb = 0
    foreach ($tool in $tools.PSObject.Properties) {
        foreach ($v in @($tool.Value)) {
            $active = $v.PSObject.Properties['active']
            $path = $v.PSObject.Properties['install_path']
            if ($active -and $active.Value -and $path -and $path.Value) { $mb += Get-DirSizeMB $path.Value }
        }
    }
    $mb
}

# Short of room: remove the superseded versions of every tool except the runtimes the
# published Python/LSP environments run on (and uv, which builds them); their cleanup
# stays `mise run tool-env --clean`. $false when there was nothing it could remove.
function Remove-SupersededTools {
    $prunable = Get-MiseToolList '--prunable'
    if ($null -eq $prunable) { return $false }
    $names = @($prunable.PSObject.Properties | ForEach-Object { $_.Name } | Where-Object { @('node', 'python', 'uv') -notcontains $_ })
    if ($names.Count -eq 0) { return $false }
    Write-Warn "Short of disk space for the mise tools: removing the superseded versions of $($names.Count) tool(s) first (a shell already open may still point at a removed version: restart it)"
    # A version still running can't be deleted on Windows; whatever did go is measured next.
    Invoke-Native { & mise -C $env:USERPROFILE prune --yes @names | Out-Host }
    return $true
}

function Get-DirSizeMB {
    param([string]$Path)
    if (-not (Test-Path -LiteralPath $Path)) { return 0 }
    $sum = (Get-ChildItem -LiteralPath $Path -Recurse -File -Force -ErrorAction SilentlyContinue | Measure-Object Length -Sum).Sum
    [math]::Floor([double]$sum / 1MB)
}

# $null when the drive can't be read (missing, not ready, a UNC path). Check IsReady
# first: PowerShell swallows a throwing property getter and AvailableFreeSpace reads as 0.
function Get-FreeSpaceMB {
    param([string]$Path)
    try {
        $drive = [System.IO.DriveInfo]::new([System.IO.Path]::GetPathRoot([System.IO.Path]::GetFullPath($Path)))
        if (-not $drive.IsReady) { return $null }
        [math]::Floor($drive.AvailableFreeSpace / 1MB)
    } catch { $null }
}

# `mise bootstrap --only dotfiles,tools`: the [dotfiles] entries and every tool;
# `--only` keeps the sudo-only [bootstrap.files] out. A host's first apply passes
# --force-dotfiles (a target can already be a differing real file); $FirstApplyMarker
# then stops it, so a later real conflict surfaces. After a good tools phase, as
# scripts/lib/mise-install.sh does on Linux: shims on PATH (later steps need jq,
# uv). The post-tools hook owns dependency environments and reshimming.
function Invoke-MiseBootstrap {
    $phases = @()
    if (-not $SkipDotfiles) { $phases += 'dotfiles' }
    if (-not $SkipToolInstall) { $phases += 'tools' }
    if ($phases.Count -eq 0) {
        Write-Log "mise bootstrap skipped (-SkipDotfiles -SkipToolInstall)"
        return
    }

    Initialize-MiseEnv

    if (-not (Get-Command mise -ErrorAction SilentlyContinue)) {
        Write-Warn "mise not on PATH after install. Open a new shell and re-run, or install manually from https://mise.jdx.dev/installing-mise.html"
        return
    }

    $forceFlags = @()
    if (-not $SkipDotfiles) {
        # Before the apply: templates guard vars.*, but real values shape the git identity.
        Invoke-EnsureConfigLocal
        if (-not (Test-Path -LiteralPath $FirstApplyMarker)) {
            $forceFlags = @('--force-dotfiles')
            Write-Log "First dotfiles apply on this host -- passing --force-dotfiles (marker absent: $FirstApplyMarker)"
        }
    }

    # Every mise call runs from %USERPROFILE% (-C), as the ws* commands do,
    # so a project mise.toml in the caller's cwd can't change what resolves.
    # Native stderr must not trip EAP=Stop (PS 5.1 wraps it as errors).
    $miseCd = @('-C', $env:USERPROFILE)

    # Without config.windows.toml loaded (miserc.toml ignored), the Windows dotfiles and winget
    # apps would be skipped silently; a failing `config ls` (min_version, a TOML error) stops
    # too. --json: the table output truncates to the console width.
    $lsOut = @(Invoke-Native { & mise @miseCd config ls --json 2>&1 | ForEach-Object { "$_" } })
    $lsCode = $LASTEXITCODE
    if ($lsCode -ne 0) {
        $head = @($lsOut | Where-Object { $_.Trim() } | Select-Object -First 5) -join "`n  "
        Write-Fail "'mise config ls' failed (exit $lsCode) -- an older mise than config.toml's min_version? re-run .\bootstrap.ps1 after a download succeeds:`n  $head"
    }
    if (($lsOut -join "`n") -notmatch 'config\.windows\.toml') {
        Write-Fail "mise did not load config.windows.toml, so miserc.toml (windows) was not honoured -- -RepoPath outside %USERPROFILE%\.config\mise? Stopping before mise bootstrap; 'mise -C `$env:USERPROFILE config ls' shows what loaded."
    }

    if (-not $SkipToolInstall) { Assert-ToolsDiskSpace }

    $onlyPhases = $phases -join ','
    Write-Log "Running mise bootstrap --only $onlyPhases (source: $RepoPath)..."
    $bootstrapArgs = $miseCd + @('bootstrap', '--only', $onlyPhases, '--yes') + $forceFlags
    & mise @bootstrapArgs
    if ($LASTEXITCODE -ne 0) {
        Write-Fail @"
mise bootstrap (--only $onlyPhases) failed -- see the failing phase above.

A dotfiles conflict aborts the WHOLE dotfiles phase (one bad entry blocks
every entry -- nothing gets applied). If the failure names a target that
already exists as a real file:
  1. resolve that one entry directly:  mise dot apply --force <the path mise named above>
  2. then re-run:                      .\bootstrap.ps1
Any other failure (the tools phase) is idempotent to retry -- fix what's
reported above and re-run.
"@
    }
    Write-Ok "mise bootstrap (--only $onlyPhases) complete"

    if (-not $SkipDotfiles -and -not (Test-Path -LiteralPath $FirstApplyMarker)) {
        $markerDir = Split-Path $FirstApplyMarker -Parent
        if (-not (Test-Path $markerDir)) { New-Item -ItemType Directory -Force -Path $markerDir | Out-Null }
        New-Item -ItemType File -Force -Path $FirstApplyMarker | Out-Null
        Write-Ok "dotfiles first-apply marker written ($FirstApplyMarker) -- future runs no longer force-reclaim dotfiles targets"
    }

    if (-not $SkipToolInstall) {
        Add-ToUserPath $MiseShims
        Update-SessionPath
        # The post-tools task has already published checked dependency launchers.
        # Keep old runtimes available for rollback; cleanup is explicit.
    }

    if (-not $SkipDotfiles) { Invoke-WslConfigReminder }
}

# =============================================================================
# AFTER MISE: shell, terminals, Claude, python-env, font, SSH key
# =============================================================================

# With Documents redirected (OneDrive), $PROFILE is in the redirected dir but the
# dotfiles deploy to the literal %USERPROFILE%\Documents\PowerShell, so a loader
# at each real $PROFILE dot-sources it. No-op when Documents isn't redirected.
function Invoke-ProfileShim {
    $canonical = Join-Path $env:USERPROFILE "Documents\PowerShell\Microsoft.PowerShell_profile.ps1"
    if (-not (Test-Path $canonical)) {
        Write-Warn "Canonical PowerShell profile not at $canonical — skipping profile shim."
        return
    }
    $realDocs    = [Environment]::GetFolderPath("MyDocuments")
    $literalDocs = Join-Path $env:USERPROFILE "Documents"
    if ([string]::IsNullOrEmpty($realDocs) -or ($realDocs -eq $literalDocs)) {
        Write-Ok "Documents not redirected — PowerShell loads the managed profile directly."
        return
    }

    Write-Log "Documents redirected to $realDocs — installing profile loader(s)..."
    $loader = @'
# Loader (managed by bootstrap.ps1) — Documents is redirected (OneDrive / folder
# redirection), so PowerShell loads $PROFILE from here. Source the
# dotfiles-managed canonical profile at the literal %USERPROFILE%\Documents.
$canonical = Join-Path $env:USERPROFILE "Documents\PowerShell\Microsoft.PowerShell_profile.ps1"
if (Test-Path $canonical) { . $canonical }
'@
    foreach ($sub in @("WindowsPowerShell", "PowerShell")) {
        $dir    = Join-Path $realDocs $sub
        $target = Join-Path $dir "Microsoft.PowerShell_profile.ps1"
        if (-not (Test-Path $dir)) { New-Item -ItemType Directory -Force -Path $dir | Out-Null }
        # Back up a hand-written profile once, never clobber it silently.
        if ((Test-Path $target) -and -not (Select-String -Path $target -Pattern "managed by bootstrap.ps1" -Quiet)) {
            $bak = "$target.pre-dotfiles.bak"
            if (-not (Test-Path $bak)) { Copy-Item $target $bak -Force; Write-Warn "Backed up existing $sub profile to $bak" }
        }
        Set-Content -Path $target -Value $loader -Encoding UTF8
        Write-Ok "Profile loader installed: $target"
    }
    Write-Warn "Restart PowerShell to pick up the managed profile."
}

# <Exe> in `mise where <Tool>` (a versioned dir), or $null when mise, the tool or the exe is missing.
function Get-MiseToolExe {
    param([string]$Tool, [string]$Exe)
    if (-not (Get-Command mise -ErrorAction SilentlyContinue)) { return $null }
    $out = @(Invoke-Native { & mise -C $env:USERPROFILE where $Tool 2>$null }); $code = $LASTEXITCODE
    if (($code -ne 0) -or ($out.Count -eq 0) -or -not "$($out[0])".Trim()) { return $null }
    $path = Join-Path "$($out[0])".Trim() $Exe
    if (Test-Path -LiteralPath $path) { return $path }
    return $null
}

# mise's GUI zips ship no Start Menu shortcut: a fixed per-user <Name>.lnk (.Save()
# overwrites, so no duplicates), re-pointed when a version bump moves the exe.
# dnGrep and LogExpert aren't installed (their pins are commented out in config.toml):
# uncomment an entry here with its pin (a comma between two entries).
$MiseShortcuts = @(
    # @{ Name = "dnGrep"; Tool = "github:dnGrep/dnGrep"; Exe = "dnGREP.exe"; Description = "dnGrep — search and replace in files (grep GUI)" }
    # @{ Name = "LogExpert"; Tool = "github:LogExperts/LogExpert"; Exe = "LogExpert.exe"; Description = "LogExpert — tabbed log-file viewer with tail-follow" }
)
function Invoke-StartMenuShortcuts {
    foreach ($tool in $MiseShortcuts) {
        $exe = Get-MiseToolExe -Tool $tool.Tool -Exe $tool.Exe
        if (-not $exe) {
            Write-Warn "Skipping $($tool.Name) Start Menu shortcut — $($tool.Exe) not found via 'mise where $($tool.Tool)'."
            continue
        }

        $lnk = Join-Path ([Environment]::GetFolderPath('Programs')) "$($tool.Name).lnk"

        try {
            $existed = Test-Path $lnk
            $wsh = New-Object -ComObject WScript.Shell
            try {
                # CreateShortcut loads an existing .lnk, so a matching target skips the rewrite.
                $sc = $wsh.CreateShortcut($lnk)
                if ($existed -and ($sc.TargetPath -eq $exe)) {
                    Write-Ok "$($tool.Name) Start Menu shortcut already present"
                    continue
                }
                $sc.TargetPath       = $exe
                $sc.WorkingDirectory = $env:USERPROFILE
                $sc.Description       = $tool.Description
                $sc.Save()
                if ($existed) {
                    Write-Ok "$($tool.Name) Start Menu shortcut updated (target: $exe)"
                } else {
                    Write-Ok "$($tool.Name) Start Menu shortcut created at $lnk"
                }
            } finally {
                [void][Runtime.InteropServices.Marshal]::ReleaseComObject($wsh)
            }
        } catch {
            Write-Warn "Could not create the $($tool.Name) Start Menu shortcut: $($_.Exception.Message)"
        }
    }
}

# Each concrete Host alias in the untracked ~\.ssh\config.local (the public repo has
# no hosts) becomes an "SSH: <alias>" WT profile and Warp Tab Config. Patterns,
# negations and aliases that need quoting are skipped; Include isn't followed.
function Get-SshLauncherHosts {
    param([string]$Path = (Join-Path $env:USERPROFILE ".ssh\config.local"))
    $aliases = New-Object System.Collections.Generic.List[string]
    if (-not (Test-Path -LiteralPath $Path)) { return }
    foreach ($line in [System.IO.File]::ReadAllLines($Path)) {
        if ($line -notmatch '^\s*Host(?:\s*=\s*|\s+)(.+)$') { continue }
        foreach ($token in (($Matches[1] -replace '\s#.*$', '').Trim() -split '\s+')) {
            if (-not $token -or $token -match '[*?!]') { continue }
            if ($token -notmatch '^[A-Za-z0-9._@-]+$') {
                Write-Warn "Skipping SSH host alias with unsafe characters: $token"
                continue
            }
            if (-not $aliases.Contains($token)) { $aliases.Add($token) }
        }
    }
    $aliases.ToArray()
}

# RFC 4122 v5 GUID over UTF-16LE names (WT's fragment convention: namespace -> app ->
# profile name), so a profile keeps its identity across regenerations.
function New-Uuid5 {
    param([Parameter(Mandatory)][Guid]$Namespace, [Parameter(Mandatory)][string]$Name)
    $ns = $Namespace.ToByteArray()
    [Array]::Reverse($ns, 0, 4); [Array]::Reverse($ns, 4, 2); [Array]::Reverse($ns, 6, 2)  # to big-endian
    $nameBytes = [System.Text.Encoding]::Unicode.GetBytes($Name)
    $sha1 = [System.Security.Cryptography.SHA1]::Create()
    try { $hash = $sha1.ComputeHash($ns + $nameBytes) } finally { $sha1.Dispose() }
    $b = $hash[0..15]
    $b[6] = [byte](($b[6] -band 0x0F) -bor 0x50)   # version 5
    $b[8] = [byte](($b[8] -band 0x3F) -bor 0x80)   # RFC 4122 variant
    [Array]::Reverse($b, 0, 4); [Array]::Reverse($b, 4, 2); [Array]::Reverse($b, 6, 2)     # back to GUID layout
    return [Guid]::new([byte[]]$b)
}

# Only Fragments\workstation is owned here, rewritten every run so a removed host
# disappears; other apps' fragments and the tracked settings.json are never touched.
function Invoke-WindowsTerminalFragments {
    if (-not (Test-WindowsTerminalPresent)) {
        Write-Warn "Windows Terminal not detected — skipping its SSH host profiles."
        return
    }
    $fragDir = Join-Path $env:LOCALAPPDATA "Microsoft\Windows Terminal\Fragments\workstation"
    try {
        Get-ChildItem -Path $fragDir -Filter "*.json" -File -ErrorAction SilentlyContinue | Remove-Item -Force
        $hosts = @(Get-SshLauncherHosts)
        if ($hosts.Count -eq 0) {
            Write-Ok "Windows Terminal: no SSH host profiles (no Host entries in ~\.ssh\config.local)"
            return
        }
        if (-not (Test-Path $fragDir)) { New-Item -ItemType Directory -Path $fragDir -Force | Out-Null }
        $appNs = New-Uuid5 -Namespace ([Guid]"f65ddb7e-706b-4499-8a50-40313caf510a") -Name "workstation"
        $profiles = @(foreach ($h in $hosts) {
            [ordered]@{
                guid        = (New-Uuid5 -Namespace $appNs -Name "SSH: $h").ToString("B")
                name        = "SSH: $h"
                commandline = "ssh -t $h hcs main"
                tabTitle    = $h
                tabColor    = "#94e2d5"
                icon        = [string][char]0xE839
            }
        })
        $json = ConvertTo-Json -InputObject ([ordered]@{ profiles = $profiles }) -Depth 5
        # PS 5.1 joins JSON lines with CRLF; write LF, UTF-8 without a BOM.
        Write-Utf8NoBom (Join-Path $fragDir "hosts.json") (($json -replace "`r`n", "`n") + "`n")
        Write-Ok "Windows Terminal SSH host profiles: $($hosts.Count) from ~\.ssh\config.local — restart Windows Terminal to see them"
    } catch {
        Write-Warn "Could not write the Windows Terminal SSH host profiles: $($_.Exception.Message)"
    }
}

# Warp's + menu has no profile list, so the local shells and each SSH host get a
# Tab Config; workstation-* files are rewritten every run, others never touched.
# Warp can't run Nushell, so pwsh launches mise's nu.exe shim (a stable path; the
# install dir is versioned); Nushell's real home is Windows Terminal.
function Invoke-WarpTabConfigs {
    if (-not (Test-InstallerPresent "Warp*")) {
        Write-Warn "Skipping Warp Tab Config generation — Warp is not installed."
        return
    }

    $dir = Join-Path $env:APPDATA "warp\Warp\data\tab_configs"
    try {
        if (-not (Test-Path $dir)) { New-Item -ItemType Directory -Force -Path $dir | Out-Null }
        Get-ChildItem -Path $dir -Filter "workstation-*.toml" -File -ErrorAction SilentlyContinue |
            Remove-Item -Force

        $configs = @{
            "workstation-wsl-almalinux-9.toml" = @'
name = "WSL: AlmaLinux-9"
title = "AlmaLinux-9"
color = "blue"

[[panes]]
id = "main"
type = "terminal"
shell = "pwsh"
commands = ['wsl.exe --distribution AlmaLinux-9 --cd ~']
is_focused = true
'@
            "workstation-powershell.toml" = @'
name = "Windows PowerShell"
title = "PowerShell"
color = "blue"

[[panes]]
id = "main"
type = "terminal"
shell = "pwsh"
commands = []
is_focused = true
'@
            "workstation-nushell-compat.toml" = @'
name = "Nushell (compatibility)"
title = "Nushell compatibility"
color = "magenta"

[[panes]]
id = "main"
type = "terminal"
shell = "pwsh"
commands = ['& "$env:LOCALAPPDATA\mise\shims\nu.exe" --login']
is_focused = true
'@
        }
        foreach ($entry in $configs.GetEnumerator()) {
            Write-Utf8NoBom (Join-Path $dir $entry.Key) ($entry.Value.Trim() + "`n")
        }
        $hosts = @(Get-SshLauncherHosts)
        $slugs = @{}
        foreach ($h in $hosts) {
            # ssh aliases are case-sensitive but file names here are not.
            $slug = $h.ToLower() -replace '[^a-z0-9-]', '-'
            while ($slugs.ContainsKey($slug)) { $slug = "$slug-" }
            $slugs[$slug] = $true
            $body = @"
name = "SSH: $h"
title = "$h"
color = "cyan"

[[panes]]
id = "main"
type = "terminal"
shell = "pwsh"
commands = ['ssh -t $h hcs main']
is_focused = true
"@
            Write-Utf8NoBom (Join-Path $dir "workstation-ssh-$slug.toml") ($body.Trim() + "`n")
        }
        Write-Ok "Warp Tab Configs regenerated ($($configs.Count) local shells + $($hosts.Count) SSH host(s), $dir)"
    } catch {
        Write-Warn "Could not generate Warp Tab Configs: $($_.Exception.Message)"
    }
}

# dnGrep keeps settings next to the exe, in mise's versioned dir, so a seeded
# dnGrep.config.xml points them at %APPDATA%\dnGREP (expanded: dnGrep doesn't expand
# %ENV%). Seed-if-absent: dnGrep's Options dialog rewrites it; a new dir is reseeded.
function Invoke-DnGrepConfig {
    $exe = Get-MiseToolExe -Tool "github:dnGrep/dnGrep" -Exe "dnGREP.exe"
    if (-not $exe) {
        Write-Warn "Skipping dnGrep config seed — dnGREP.exe not found via 'mise where github:dnGrep/dnGrep' (tools phase skipped?)."
        return
    }

    $cfg = Join-Path (Split-Path $exe -Parent) "dnGrep.config.xml"

    # The target dirs must exist: dnGrep enumerates DataDirectory at startup and
    # crashes (DirectoryNotFoundException) on a missing one it didn't default to.
    # Read them from the file, so a user-customised location is healed too.
    if (Test-Path $cfg) {
        try {
            $existing = [xml](Get-Content -Raw $cfg)
            foreach ($dir in @($existing.DirectoryConfiguration.DataDirectory,
                               $existing.DirectoryConfiguration.LogDirectory)) {
                if ($dir -and -not (Test-Path $dir)) { New-Item -ItemType Directory -Force -Path $dir | Out-Null }
            }
        } catch {
            Write-Warn "Could not verify the dnGrep data dirs: $($_.Exception.Message)"
        }
        Write-Ok "dnGrep config already present ($cfg)"
        return
    }

    $dataDir = Join-Path $env:APPDATA "dnGREP"
    $logDir  = Join-Path $dataDir "logs"
    $xml = @"
<?xml version="1.0" encoding="utf-8"?>
<DirectoryConfiguration>
  <DataDirectory>$dataDir</DataDirectory>
  <LogDirectory>$logDir</LogDirectory>
</DirectoryConfiguration>
"@
    try {
        # Dirs first (-Force creates $dataDir too): if that fails, no config is
        # written and dnGrep keeps its exe-dir default instead of crashing.
        New-Item -ItemType Directory -Force -Path $logDir | Out-Null
        Write-Utf8NoBom $cfg $xml
        Write-Ok "dnGrep config seeded (settings dir -> $dataDir)"
    } catch {
        Write-Warn "Could not seed the dnGrep config: $($_.Exception.Message)"
    }
}

# BurntToast gives dotfiles/claude/notify.sh's WSL2 branch native Windows toasts
# when Claude Code needs attention (without it, a MessageBox).
function Invoke-InstallBurntToast {
    if ($SkipBurntToast) {
        Write-Log "BurntToast install skipped (-SkipBurntToast)"
        return
    }

    # For Windows PowerShell, not this PowerShell 7: notify.sh starts powershell.exe from WSL
    # (the WSL PATH has only that one), and each edition has its own CurrentUser module
    # folder. PSModulePath is cleared for the child, or it inherits this shell's and can't
    # load its own PowerShellGet. PSGallery is Untrusted by default, so Install-Module would
    # prompt; trust it so the install runs unattended (a missing PSGallery is skipped).
    $ps51 = Join-Path $env:SystemRoot 'System32\WindowsPowerShell\v1.0\powershell.exe'
    $install = @'
$ErrorActionPreference = 'Stop'
if (Get-Module -ListAvailable -Name BurntToast -ErrorAction SilentlyContinue) { exit 10 }
$repo = Get-PSRepository -Name PSGallery -ErrorAction SilentlyContinue
if ($repo -and $repo.InstallationPolicy -ne 'Trusted') { Set-PSRepository -Name PSGallery -InstallationPolicy Trusted }
Install-Module -Name BurntToast -Scope CurrentUser -Force -AllowClobber
exit 0
'@
    $savedModulePath = $env:PSModulePath
    try {
        $env:PSModulePath = $null
        $encoded = [Convert]::ToBase64String([Text.Encoding]::Unicode.GetBytes($install))
        $out = @(Invoke-Native { & $ps51 -NoProfile -NonInteractive -ExecutionPolicy Bypass -EncodedCommand $encoded 2>&1 | ForEach-Object { "$_" } })
        $code = $LASTEXITCODE
    } catch {
        $out = @("$_"); $code = 1
    } finally {
        $env:PSModulePath = $savedModulePath
    }
    if ($code -eq 10) { Write-Ok "BurntToast already installed"; return }
    if ($code -eq 0) { Write-Ok "BurntToast installed (Windows PowerShell, CurrentUser scope)"; return }
    Write-Warn "BurntToast install failed: $(($out | Where-Object { $_.Trim() } | Select-Object -Last 1))"
    Write-Warn "  Claude Code WSL2 notifications will fall back to a MessageBox dialog."
    Write-Warn "  Retry in a Windows PowerShell window:  Install-Module BurntToast -Scope CurrentUser"
}

function Invoke-ClaudeSettingsMerge {
    # seed (set-if-absent) -> live -> enforced (always wins): scripts\claude-settings-merge.ps1,
    # which the post-tools hook (claude-settings-win) also runs, so wsu merges too. This call
    # covers -SkipToolInstall, which runs no hook. A failure warns; it never aborts the bootstrap.
    & (Join-Path $RepoPath 'scripts\claude-settings-merge.ps1')
}

function Invoke-ClaudeSettingsLocalSeed {
    # Seed-if-absent, as on Linux: no enforced layer, so a later edit is never clobbered.
    $seedSrc = Join-Path $RepoPath "dotfiles\claude\settings.local.json"
    $dest    = Join-Path $env:USERPROFILE ".claude\settings.local.json"

    if (-not (Test-Path -LiteralPath $seedSrc)) {
        Write-Warn "missing $seedSrc -- skipping settings.local.json seed"
        return
    }
    if (Test-Path -LiteralPath $dest) {
        return # already present -- never overwrite a live file here (seed-if-absent only)
    }
    try {
        $destDir = Split-Path $dest -Parent
        if (-not (Test-Path $destDir)) { New-Item -ItemType Directory -Force -Path $destDir | Out-Null }
        Copy-Item -LiteralPath $seedSrc -Destination $dest
        Write-Ok "seeded $dest"
    } catch {
        Write-Warn "failed to seed $dest -- inspect by hand: $_"
    }
}

# The official installer verifies claude.exe against the signed manifest and it
# self-updates: not a mise tool, nor a winget GUI app (no Uninstall key). A child
# of this same PowerShell runs it because it calls `exit` on its error paths.
function Invoke-InstallClaudeCode {
    if ($SkipToolInstall) {
        Write-Log "Claude Code install skipped (-SkipToolInstall)"
        return
    }
    $claudeExe = Join-Path $env:USERPROFILE ".local\bin\claude.exe"
    if ((Get-Command claude -ErrorAction SilentlyContinue) -or (Test-Path $claudeExe)) {
        Write-Ok "Claude Code already installed (self-updates in the background)"
    } else {
        Write-Log "Installing Claude Code (official installer, manifest-verified)..."
        $tmp = Join-Path $env:TEMP "claude-install-$PID.ps1"
        try {
            Invoke-CurlRequest -Uri "https://claude.ai/install.ps1" -OutFile $tmp
            & (Get-Process -Id $PID).Path -NoProfile -ExecutionPolicy Bypass -File $tmp
            if ($LASTEXITCODE -ne 0) { throw "installer exited with code $LASTEXITCODE" }
            Write-Ok "Claude Code installed (launcher in ~\.local\bin; self-updates)"
        } catch {
            Write-Warn "Claude Code install failed: $_"
            Write-Warn "  Retry by re-running bootstrap.ps1 (leave -SkipToolInstall unset)."
        } finally {
            Remove-Item -Force $tmp -ErrorAction SilentlyContinue
        }
    }
    # The installer leaves PATH alone, and a PATH entry naming claude.exe itself (rather
    # than its folder) finds nothing, so a shell started from a fresh sign-in (Nushell
    # included) has no `claude`. Put the folder on the User PATH whenever the exe exists.
    if (Test-Path $claudeExe) { Add-ToUserPath (Split-Path $claudeExe -Parent) }
}

# mise installs JetBrainsMono Nerd Font (config.toml, as tasks/fonts uses on
# Linux); scripts/install-nerd-fonts.ps1 copies the six Mono TTFs and registers
# them per-user, plus an at-logon task, since HKCU fonts don't reliably load alone.
function Invoke-InstallNerdFonts {
    if ($SkipNerdFonts) {
        Write-Log "Nerd Fonts install skipped (-SkipNerdFonts)"
        return
    }

    $InstallScript = Join-Path $RepoPath 'scripts\install-nerd-fonts.ps1'
    if (-not (Test-Path $InstallScript)) {
        Write-Warn "Nerd Fonts installer not found at $InstallScript — skipping"
        return
    }
    $ttf = Get-MiseToolExe -Tool "github:ryanoasis/nerd-fonts" -Exe "JetBrainsMonoNerdFontMono-Regular.ttf"
    if (-not $ttf) {
        Write-Warn "Nerd Fonts skipped — 'mise where github:ryanoasis/nerd-fonts' has no JetBrainsMono Nerd Font Mono TTFs (did the tools phase fail?)"
        return
    }
    $src = Split-Path -Parent $ttf

    try {
        & $InstallScript -SourceDir $src
    } catch {
        Write-Warn "Nerd Fonts install failed: $_"
        Write-Warn "  Retry: re-run .\bootstrap.ps1, or  & '$InstallScript' -SourceDir '$src'"
    }
}

function Invoke-EnsureSshKey {
    if ($SkipKeyGen) {
        Write-Log "SSH-key check skipped (-SkipKeyGen)"
        return
    }

    if (Test-Path "$SshKey.pub") {
        Write-Ok "SSH key already present at $SshKey"
        return
    }

    if (-not (Get-Command ssh-keygen -ErrorAction SilentlyContinue)) {
        Write-Warn "ssh-keygen unavailable — install OpenSSH client and re-run, or pass -SkipKeyGen."
        return
    }

    Write-Warn "No SSH key at $SshKey"
    $ans = Read-Host "  Generate one now? [Y/n]"
    if (-not $ans) { $ans = "Y" }
    if ($ans -notmatch '^[Yy]') {
        Write-Warn "Skipped — generate later with:  ssh-keygen -t ed25519"
        return
    }

    $sshDir = Split-Path $SshKey -Parent
    if (-not (Test-Path $sshDir)) {
        New-Item -ItemType Directory -Force -Path $sshDir | Out-Null
    }

    # An empty passphrase: PowerShell 7.3+ passes '' as an empty argument; Windows PowerShell
    # drops it, and needs '""' (which 7.3+ would pass as a two-character passphrase).
    $noPassphrase = if ($PSVersionTable.PSVersion -ge [version]'7.3') { '' } else { '""' }
    ssh-keygen -t ed25519 -f $SshKey -N $noPassphrase -C "$env:USERNAME@$env:COMPUTERNAME"
    if ($LASTEXITCODE -ne 0) {
        Write-Fail "ssh-keygen failed"
    }
    Write-Ok "Generated $SshKey"
}

# =============================================================================
# RUN SEQUENCE
# =============================================================================

# Get the checkout current, then run the rest from the checkout's own bootstrap.ps1:
# PowerShell runs the copy it parsed, so after a pull old code would drive the new
# tree. The re-run (same switches, minus -Reinstall/-Yes) skips this block. Started from
# Windows PowerShell, the re-run is on PowerShell 7 (Get-HandoverShell installs mise's):
# everything below this block runs there.
if (-not $MaintenanceOnly -and -not $env:WORKSTATION_BOOTSTRAP_PULLED) {
    if ($Reinstall) { Invoke-Reinstall }
    Invoke-Preflight
    Invoke-CloneRepo
    $env:WORKSTATION_BOOTSTRAP_PULLED = '1'
    $pass = @{}
    foreach ($k in $PSBoundParameters.Keys) {
        if ($k -notin 'Reinstall', 'Yes') { $pass[$k] = $PSBoundParameters[$k] }
    }
    $next = Join-Path $RepoPath "bootstrap.ps1"
    $pwsh = Get-HandoverShell -Install
    if ($pwsh) {
        $passArgs = @(ConvertTo-ArgumentList $pass)
        & $pwsh -NoProfile -ExecutionPolicy Bypass -File $next @passArgs
    } else {
        & $next @pass
    }
    exit $LASTEXITCODE
}
# A run that skipped the block above but is on Windows PowerShell (-MaintenanceOnly from a
# wsu that began before this host had PowerShell 7) moves over too when one is installed.
$pwsh = Get-HandoverShell
if ($pwsh) {
    $passArgs = @(ConvertTo-ArgumentList $PSBoundParameters)
    & $pwsh -NoProfile -ExecutionPolicy Bypass -File $PSCommandPath @passArgs
    exit $LASTEXITCODE
}
if (-not $MaintenanceOnly) {
    Invoke-ToolInstall
    Invoke-MiseBootstrap
    Install-WingetApps
    Invoke-InstallBurntToast
    Invoke-InstallClaudeCode
}
Invoke-StartMenuShortcuts # per-user Start Menu .lnks for the mise-installed GUI tools (none today)
Invoke-WarpTabConfigs     # regenerate Warp Tab Configs (local shells + ~\.ssh\config.local hosts) — self-heals
Invoke-WindowsTerminalFragments # Windows Terminal "SSH: <host>" profiles from ~\.ssh\config.local — self-heals
# dnGrep is not installed (config.toml): uncomment with its pin.
# Invoke-DnGrepConfig     # seed dnGrep.config.xml (settings dir -> %APPDATA%\dnGREP; re-seeded per mise install dir)
Invoke-ProfileShim        # bridge Documents redirection (OneDrive) so $PROFILE loads the managed profile
Invoke-ClaudeSettingsMerge     # ~/.claude/settings.json seed+live+enforced jq merge
Invoke-ClaudeSettingsLocalSeed # ~/.claude/settings.local.json seed-if-absent
Invoke-InstallNerdFonts   # JetBrainsMono Nerd Font Mono from mise — per-user registration + logon task
if ($MaintenanceOnly) { exit 0 }
Invoke-EnsureSshKey

Write-Host ""
Write-Host "${Bold}Bootstrap complete.${Reset}"
Write-Host ""
Write-Host "Open a NEW shell so the updated User PATH (${Bold}$WsMise\bin${Reset}, ${Bold}$MiseShims${Reset} — mise and its tools)"
Write-Host "and the mise-applied dotfiles pick up — starship prompt, git aliases, etc."
Write-Host ""
Write-Host "${Bold}Three terminals are managed.${Reset} Warp is the day-to-day one: it opens into"
Write-Host "AlmaLinux-9 (WSL zsh), and its + menu carries the generated Tab Configs for"
Write-Host "WSL, PowerShell and Nushell-compat. Windows Terminal stays fully configured as"
Write-Host "the compatibility path: Nushell is its default profile, and it keeps the"
Write-Host "Windows default-terminal-application role (Warp cannot take it). Warp"
Write-Host "hot-reloads its settings but needs a restart to notice new Tab Configs."
Write-Host "WezTerm (Start Menu) starts in Nushell; CTRL+SHIFT+H lists its keys and CTRL+ALT+L"
Write-Host "opens its launcher (Nushell, PowerShell, AlmaLinux-9, the ~\.ssh\config.local hosts)."
Write-Host ""
Write-Host "Not installed by this script (install yourself if you want it):"
Write-Host "  VSCode  — its dotfiles are already deployed."
Write-Host ""

# Skipped when the list is missing (a partial clone or an older snapshot).
$appList = Join-Path $RepoPath "docs\windows\application_list.md"
if (Test-Path $appList) {
    Write-Host "${Bold}Hand-install shopping list${Reset} (docs\windows\application_list.md):"
    # -Encoding UTF8: the list has no BOM, and 5.1's default (the ANSI code page) mangles its em dashes.
    Get-Content -Encoding UTF8 $appList | ForEach-Object { Write-Host "  $_" }
    Write-Host ""
}

Write-Host "Editing dotfiles (new Nushell/PowerShell shell):"
Write-Host "  wse <path>   # edit a tracked file in the repo source"
Write-Host "  wsd          # see what would change"
Write-Host "  wsa          # apply; asks first if a deployed file has a local edit it would overwrite"
Write-Host "  wsr          # record an app's own edit to a deployed file back into the repo"
exit 0
