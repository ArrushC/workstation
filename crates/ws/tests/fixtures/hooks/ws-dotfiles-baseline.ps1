#Requires -Version 7.0
# The form scripts/ws-dotfiles-baseline.ps1 takes when the Windows hooks run the ws binary
# (phase 1, stage 8). The task dotfiles-baseline-win runs it after every dotfiles apply. It
# never fails a bootstrap: the apply has happened, and a baseline that was not recorded
# only means more is backed up next time.
#
# The binary is the one this checkout pins, found through mise as the pre-apply script
# finds it (the path read as UTF-8, by a pipe this script opens itself).
$ErrorActionPreference = 'Stop'
$tool = 'github:ArrushC/workstation'

try {
    $start = [System.Diagnostics.ProcessStartInfo]::new('mise')
    $start.UseShellExecute = $false
    $start.RedirectStandardOutput = $true
    $start.StandardOutputEncoding = [System.Text.UTF8Encoding]::new($false)
    foreach ($argument in @('-C', $env:USERPROFILE, 'where', $tool)) { $start.ArgumentList.Add($argument) }
    $process = [System.Diagnostics.Process]::Start($start)
    $where = $process.StandardOutput.ReadToEnd().Trim()
    $process.WaitForExit()
    if ($process.ExitCode -ne 0 -or -not $where) {
        [Console]::Error.WriteLine('ws baseline: the ws this checkout pins is not installed yet: skipped')
        exit 0
    }
    & (Join-Path $where 'ws.exe') baseline record
}
catch {
    [Console]::Error.WriteLine("ws baseline: not recorded ($($_.Exception.Message))")
}
exit 0
