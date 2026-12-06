#Requires -Version 7.0
# The post-tools hook on Windows (task ws-activate-win): make the ws this checkout pins this
# host's ws, a copy at %LOCALAPPDATA%\workstation\bin\ws.exe.
#
# It starts `ws activate` from the exact release mise installed for this checkout's pin, found
# through mise (the path read as UTF-8 by a pipe this script opens itself): never from the copy
# in the pointer directory, which is the thing being replaced and may still be an older
# release. `ws activate` itself refuses a binary that is not the pinned version, and replaces
# only a copy it put there.
#
# It never fails a bootstrap. Nothing depends on the pointer to provision a host, so a pointer
# that could not be written is said, loudly, and the bootstrap carries on. If endpoint
# protection blocks the copy, that is the answer: nothing here retries around it.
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
        [Console]::Error.WriteLine('ws activate: mise names no installed ws for this checkout''s pin, so the pointer was not touched (mise -C ~ run update-windows installs it)')
        exit 0
    }
    & (Join-Path $where 'ws.exe') activate
    if ($LASTEXITCODE -ne 0) {
        [Console]::Error.WriteLine("ws activate: the pointer was NOT updated (the reason is above); it is as it was. README: 'When ws is missing, stale or not ours'")
    }
}
catch {
    [Console]::Error.WriteLine("ws activate: the pointer was NOT updated ($($_.Exception.Message)); it is as it was. README: 'When ws is missing, stale or not ours'")
}
exit 0
