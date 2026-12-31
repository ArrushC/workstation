#!/usr/bin/env pwsh
# check-ps.ps1 -- run PSScriptAnalyzer over the repo's PowerShell scripts.
# Single source for `mise run ps-lint` and the CI `powershell` job. Exits non-zero
# if any finding at Warning or Error remains after PSScriptAnalyzerSettings.psd1.
$ErrorActionPreference = 'Stop'

$repoRoot = Split-Path -Parent $PSScriptRoot   # scripts/ -> repo root
$settings = Join-Path $repoRoot 'PSScriptAnalyzerSettings.psd1'

$targets = @(
    'bootstrap.ps1',
    'investigate/corrections/cloud.ps1',
    'investigate/corrections/endpoint/rehearse.ps1',
    'investigate/corrections/endpoint/ws-031-writes.ps1',
    'investigate/corrections/wsl/run.ps1',
    'scripts/install-nerd-fonts.ps1',
    'scripts/test-curl.ps1',
    'scripts/test-config-local.ps1',
    'scripts/test-ssh-launchers.ps1',
    'scripts/test-mise-env.ps1',
    'scripts/test-winget-apps.ps1',
    'scripts/test-python-fonts.ps1',
    'scripts/claude-settings-merge.ps1',
    'scripts/update.ps1',
    'scripts/test-claude-settings-merge.ps1',
    'scripts/wezterm-nightly.ps1',
    'scripts/test-wezterm-nightly.ps1',
    'scripts/herdr-app.ps1',
    'scripts/ws-bench.ps1',
    'scripts/test-ws-bench.ps1',
    'scripts/test-ws-completion.ps1',
    'crates/ws/src/hooks/ws-dotfiles-snapshot.ps1',
    'scripts/ws-dotfiles-snapshot.ps1',
    'scripts/ws-dotfiles-baseline.ps1',
    'scripts/ws-activate.ps1',
    'scripts/test-upgrade-matrix.ps1',
    'docs/superpowers/acceptance/stage9.1-accept.ps1',
    'crates/ws/src/hooks/ws-dotfiles-baseline.ps1',
    'scripts/test-herdr-app.ps1',
    'scripts/kiri.ps1',
    'scripts/test-kiri.ps1',
    'scripts/test-wezterm-config.ps1',
    'dotfiles/windows/Documents/WindowsPowerShell/Microsoft.PowerShell_profile.ps1',
    'scripts/lib/test-helpers.ps1',
    'scripts/lib/fetch.ps1',
    'scripts/ws-install-check.ps1',
    'scripts/check-ps.ps1'
) | ForEach-Object { Join-Path $repoRoot $_ }

if (-not (Get-Module -ListAvailable -Name PSScriptAnalyzer)) {
    Write-Error 'PSScriptAnalyzer not installed. Run: Install-Module PSScriptAnalyzer -Scope CurrentUser'
    exit 2
}

$results = foreach ($t in $targets) {
    Invoke-ScriptAnalyzer -Path $t -Settings $settings
}

if ($results) {
    $results |
        Sort-Object ScriptName, Line |
        Format-Table -AutoSize Severity, ScriptName, Line, RuleName, Message |
        Out-String -Width 200 |
        Write-Host
    $n = ($results | Measure-Object).Count
    Write-Host "PSScriptAnalyzer: $n finding(s) at Warning+ (see above)" -ForegroundColor Red
    exit 1
}

Write-Host "PSScriptAnalyzer: clean (Warning+) over $($targets.Count) files" -ForegroundColor Green
exit 0
