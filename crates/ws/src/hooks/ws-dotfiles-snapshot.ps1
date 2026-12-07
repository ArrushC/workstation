#Requires -Version 7.0
# The form scripts/ws-dotfiles-snapshot.ps1 takes when the Windows hooks run the ws binary
# (phase 1, stage 8). The task dotfiles-snapshot-win runs it before every dotfiles apply.
# ws check-repo compares it with the form the pinned binary knows, byte for byte: change
# anything here, a comment included, and the binary must be released knowing it first.
#
# The binary it runs is the one this checkout pins, found through mise every time: never
# through the pointer under %LOCALAPPDATA%\workstation\bin, which may not exist yet or may
# still be an older release. If the pinned binary is not installed it is installed (that
# one tool only). Whatever stops the snapshot from running and succeeding stops the apply:
# mise missing, the binary missing, not installable, not startable, killed, or exiting with
# anything but 0. Exit 3 is the status mise's bootstrap stops on, and the task turns any
# other failure of this script, PowerShell not starting included, into 3 as well.
#
# mise prints the install directory as UTF-8. It is read as UTF-8 here, by a pipe this
# script opens itself, so a profile directory with characters outside ASCII is read right
# whatever the console's code page is.
$ErrorActionPreference = 'Stop'
$tool = 'github:ArrushC/workstation'

function Stop-Apply([string] $Why) {
    [Console]::Error.WriteLine("ws: PRE-APPLY CHECK FAILED: $Why The apply is stopped.")
    exit 3
}

# Run mise for this account's home directory; its exit status and what it printed.
function Invoke-Mise([string[]] $Arguments) {
    $start = [System.Diagnostics.ProcessStartInfo]::new('mise')
    $start.UseShellExecute = $false
    $start.RedirectStandardOutput = $true
    $start.StandardOutputEncoding = [System.Text.UTF8Encoding]::new($false)
    foreach ($argument in @('-C', $env:USERPROFILE) + $Arguments) { $start.ArgumentList.Add($argument) }
    $process = [System.Diagnostics.Process]::Start($start)
    $printed = $process.StandardOutput.ReadToEnd()
    $process.WaitForExit()
    [pscustomobject]@{ Code = $process.ExitCode; Out = $printed.Trim() }
}

try {
    $where = Invoke-Mise @('where', $tool)
    if ($where.Code -ne 0 -or -not $where.Out) {
        $install = Invoke-Mise @('install', $tool)
        if ($install.Out) { [Console]::Error.WriteLine($install.Out) }
        if ($install.Code -ne 0) {
            Stop-Apply 'the ws this checkout pins is not installed and could not be installed, so nothing can check what the apply would overwrite.'
        }
        $where = Invoke-Mise @('where', $tool)
        if ($where.Code -ne 0 -or -not $where.Out) {
            Stop-Apply 'mise installed the ws this checkout pins and cannot say where.'
        }
    }
    $ws = Join-Path $where.Out 'ws.exe'
    & $ws baseline snapshot
    if ($LASTEXITCODE -ne 0) { exit 3 }
}
catch {
    Stop-Apply "the pre-apply check could not run ($($_.Exception.Message))."
}
exit 0
