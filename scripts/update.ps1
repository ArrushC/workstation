# Windows update task: mise owns the bootstrap, just as tasks/update does on Linux.
param([switch]$Pulled, [Parameter(ValueFromRemainingArguments=$true)][string[]]$BootstrapArgs)
$ErrorActionPreference = 'Stop'
$repo = Split-Path -Parent $PSScriptRoot
if (-not $Pulled) {
    git -C $repo pull --ff-only --prune
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
    # Read the newly pulled script before running the bootstrap, in this same PowerShell
    # (pwsh from the task; a wsu that began on an older checkout's task is still on
    # powershell.exe, and bootstrap.ps1 -MaintenanceOnly moves itself to pwsh).
    & (Get-Process -Id $PID).Path -NoProfile -ExecutionPolicy Bypass -File $PSCommandPath -Pulled @BootstrapArgs
    exit $LASTEXITCODE
}
mise -C $env:USERPROFILE bootstrap --only 'dotfiles,tools' --yes @BootstrapArgs
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
# An explicitly scoped update applies only its requested phases. Ordinary updates
# reuse bootstrap's user integrations; no second clone, UAC or app installation.
if (-not $BootstrapArgs -or $BootstrapArgs.Count -eq 0) {
    & (Join-Path $repo 'bootstrap.ps1') -RepoPath $repo -MaintenanceOnly -SkipKeyGen -SkipElevated
}
exit $LASTEXITCODE
