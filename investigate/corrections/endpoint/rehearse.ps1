<#
rehearse.ps1: tries ws-031-writes.ps1 on a GitHub-hosted Windows runner, with Windows PowerShell 5.1. Never to be
run anywhere else. -Script: the script with its four placeholders; -Release: a directory with the candidate's ws.exe
and stand-in.exe; -Broken: one with a debug build of the same (its writes can be made to fail).
#>
param([Parameter(Mandatory = $true)][string]$Script, [Parameter(Mandatory = $true)][string]$Release, [Parameter(Mandatory = $true)][string]$Broken, [string]$Built = 'a rehearsal')
Set-StrictMode -Version 2.0
$ErrorActionPreference = 'Stop'
if ($env:GITHUB_ACTIONS -ne 'true' -or $env:RUNNER_ENVIRONMENT -ne 'github-hosted') { throw 'only on a GitHub-hosted runner' }
if ($PSVersionTable.PSVersion.Major -ne 5) { throw 'only with Windows PowerShell 5.1' }
$env:PSModulePath = Join-Path $PSHOME 'Modules'
$ps51 = Join-Path $env:SystemRoot 'System32\WindowsPowerShell\v1.0\powershell.exe'
$temp = Join-Path ([IO.Path]::GetFullPath($env:USERPROFILE)) 'AppData\Local\Temp'
$work = Join-Path $env:RUNNER_TEMP 'rehearsal'
[void][IO.Directory]::CreateDirectory($work)
$text = [IO.File]::ReadAllText([IO.Path]::GetFullPath($Script))
$script:failures = 0
function Check([bool]$Good, [string]$What) { if ($Good) { "PASS $What" } else { $script:failures++; "FAIL $What" } }
function Get-Sum([string]$Path) {
    $sha = [Security.Cryptography.SHA256]::Create()
    try { return ([BitConverter]::ToString($sha.ComputeHash([IO.File]::ReadAllBytes($Path))) -replace '-', '').ToLowerInvariant() } finally { $sha.Dispose() }
}
function New-Copy([string]$Name, [string]$Programs, [string[]]$Change = @()) {
    $is = $text.Replace('@SAYS@', (& (Join-Path $Programs 'ws.exe') --version).Trim()).Replace('@WS@', (Get-Sum (Join-Path $Programs 'ws.exe'))).Replace('@STANDIN@', (Get-Sum (Join-Path $Programs 'stand-in.exe'))).Replace('@BUILT@', $Built)
    for ($i = 0; $i -lt $Change.Count; $i += 2) {
        if (-not $is.Contains($Change[$i])) { throw "nothing to change: $($Change[$i])" }
        $is = $is.Replace($Change[$i], $Change[$i + 1])
    }
    $path = Join-Path $work "$Name.ps1"
    [IO.File]::WriteAllText($path, $is)
    return $path
}
function Invoke-It([string]$Path, [string[]]$Words) {
    $ErrorActionPreference = 'Continue'
    $lines = @(& $ps51 -NoProfile -ExecutionPolicy Bypass -File $Path @Words 2>&1 | ForEach-Object { [string]$_ })
    $code = $LASTEXITCODE
    $where = @($lines | Where-Object { $_ -match '^working in (.+)$' } | ForEach-Object { $_.Substring(11) })
    foreach ($line in $lines) { [Console]::Out.WriteLine('    | ' + $line.Replace($temp, '<Temp>')) }
    return @{ Code = $code; Lines = $lines; Root = $(if ($where.Count) { $where[0] } else { '' }) }
}
function Get-Said([hashtable]$Run, [string]$Start) { return @($Run.Lines | Where-Object { $_.StartsWith($Start) }).Count }
function Get-Mine { return @([IO.Directory]::GetDirectories($temp, 'ws-031-writes-*')) }

'== as a person runs it, in a window whose variables lead elsewhere'
$canary = Join-Path $work 'canary'
[void][IO.Directory]::CreateDirectory((Join-Path $canary 'dotfiles'))
[IO.File]::WriteAllText((Join-Path $canary 'workspaces.json'), 'mine')
foreach ($name in 'WS_STATE_DIR', 'WS_CONFIG_DIR', 'WS_REPO', 'XDG_STATE_HOME') { [Environment]::SetEnvironmentVariable($name, $canary) }
$whole = New-Copy 'whole' $Release
$run = Invoke-It $whole @('-Candidate', $Release)
Check ($run.Code -eq 0) "it ends with 0: $($run.Code)"
foreach ($what in 'open --cd, candidate: 100 runs, 0 wrong', 'reconcile, candidate: 100 runs, 0 wrong', 'baseline put-back, candidate: 100 runs, 0 wrong', 'open --cd, released-0.3.0: 100 runs, 0 wrong', 'reconcile, released-0.3.0: 100 runs, 0 wrong', 'candidate: 0 temporary or kept files left', 'released-0.3.0: 0 temporary or kept files left', 'control, open --cd: a write that is skipped, with status 0, is noticed', 'control, reconcile: a write that is skipped, with status 0, is noticed', 'control, baseline put-back: a write that is skipped, with status 0, is noticed', 'RESULT, candidate: every write', 'RESULT, released-0.3.0: every write') {
    Check (@($run.Lines | Where-Object { $_.StartsWith($what) }).Count -eq 1) "the report says: $what"
}
$report = [IO.File]::ReadAllText((Join-Path $run.Root 'out\report.txt'))
Check (-not ($report -match [regex]::Escape($env:USERNAME)) -and -not ($report -match [regex]::Escape($env:COMPUTERNAME)) -and $report -notmatch '[A-Za-z]:\\') 'the report has no path and no name'
Check (@([IO.Directory]::GetFileSystemEntries($canary, '*', 'AllDirectories')).Count -eq 2 -and [IO.File]::ReadAllText((Join-Path $canary 'workspaces.json')) -eq 'mine') 'what the variables of the window lead to is as it was'
foreach ($name in 'WS_STATE_DIR', 'WS_CONFIG_DIR', 'WS_REPO', 'XDG_STATE_HOME') { [Environment]::SetEnvironmentVariable($name, $null) }

'== the cleanup: only what it made'
$other = Join-Path $temp 'ws-031-writes-0123abcd'
[void][IO.Directory]::CreateDirectory($other)
[IO.File]::WriteAllText((Join-Path $other 'mine.txt'), 'mine')
foreach ($no in $other, $temp, (Join-Path $run.Root 'out'), $work) {
    $kept = Invoke-It $whole @('-Remove', $no)
    Check ($kept.Code -eq 3 -and [IO.Directory]::Exists($no)) 'it keeps a directory that is not its own'
}
$link = Join-Path $run.Root 'candidate\link'
[void](New-Item -ItemType Junction -Path $link -Value $other)
$kept = Invoke-It $whole @('-Remove', $run.Root)
Check ($kept.Code -eq 3 -and [IO.File]::Exists((Join-Path $other 'mine.txt')) -and [IO.File]::Exists((Join-Path $run.Root 'out\report.txt'))) 'a link in it: nothing is removed'
[IO.Directory]::Delete($link)
$gone = Invoke-It $whole @('-Remove', $run.Root)
Check ($gone.Code -eq 0 -and -not [IO.Directory]::Exists($run.Root) -and [IO.File]::Exists((Join-Path $other 'mine.txt'))) 'it removes its own, and nothing beside it'

'== other programs than those it is for'
$mixed = Join-Path $work 'mixed'
[void][IO.Directory]::CreateDirectory($mixed)
[IO.File]::Copy((Join-Path $Broken 'ws.exe'), (Join-Path $mixed 'ws.exe'))
[IO.File]::Copy((Join-Path $Release 'stand-in.exe'), (Join-Path $mixed 'stand-in.exe'))
$stopped = Invoke-It $whole @('-Candidate', $mixed)
Check ($stopped.Code -eq 3 -and @($stopped.Lines | Where-Object { $_ -match 'is not the one that this script is for' }).Count -eq 1) 'it stops before anything is started'

'== writes that go wrong are seen (a debug build, whose replacements are made to fail)'
$short = @('$Runs = 100', '$Runs = 10')
# (Only once the control is over: that goes on with writes that go well.)
$after = "Test-Control`n# (In turn"
foreach ($how in 'gone:workspaces.json', 'gone:baseline.json', 'refused:mise\dotfiles\d\a') {
    $bad = New-Copy "bad-$($how -replace '[^a-z]', '-')" $Broken ($short + @($after, "Test-Control`n`$mine.set.WS_DEBUG_REPLACE = '$how'`n# (In turn", "`$world.set = `$set`n", "`$world.set = `$set`n    if (`$Name -eq 'candidate') { `$set.WS_DEBUG_REPLACE = '$how' }`n"))
    $run = Invoke-It $bad @('-Candidate', $Broken)
    Check ($run.Code -eq 1 -and (Get-Said $run 'RESULT, candidate: NOT ALL WELL') -eq 1 -and (Get-Said $run 'RESULT, released-0.3.0: every write') -eq 1) "$how is reported, of the candidate alone: $($run.Code)"
}
# (One write of each kind is skipped, right after others that went well, by a program that says 0.)
$loop = 'foreach ($n in 1..$Runs) {' + "`n"
foreach ($case in @(@('mine', 'candidate', 'released-0.3.0', 3, 1), @('other', 'released-0.3.0', 'candidate', 2, 2))) {
    $skips = "    `$$($case[0]).Program = `$(if (`$n -eq 7) { `$standInProgram } else { `$$($case[1] -replace '-0.3.0', '')Program })`n"
    $one = New-Copy "skips-$($case[0])" $Release ($short + @($loop, ($loop + $skips)))
    $run = Invoke-It $one @('-Candidate', $Release)
    Check ($run.Code -eq $case[4] -and (Get-Said $run "RESULT, $($case[1]): NOT ALL WELL ($($case[3]))") -eq 1 -and (Get-Said $run "RESULT, $($case[2]): every write") -eq 1) "one skipped write of each kind of $($case[1]) is counted, there alone: $($run.Code)"
    foreach ($kind in 'open --cd', 'reconcile') { Check ((Get-Said $run "$kind, $($case[1]): 10 runs, 1 wrong") -eq 1) "$kind, $($case[1]): just that one" }
}
# (What the backup has, and that there is one: changed after ws has ended.)
$ends = '    $ended = Start-Ws $World "reconcile $words ~/d/a --yes"' + "`n"
$sets = "    if (`$World.Name -eq 'candidate' -and `$N -eq 7) { foreach (`$file in [IO.Directory]::GetFiles(`$backups, 'a', 'AllDirectories')) { HOW } }`n"
foreach ($case in @(@('other', "[IO.File]::WriteAllText(`$file, 'other')", 'the backup is not what the file had before'), @('gone', '[IO.File]::Move($file, "$file.away")', 'the backup cannot be read'))) {
    $one = New-Copy "backup-$($case[0])" $Release ($short + @($ends, ($ends + $sets.Replace('HOW', $case[1]))))
    $run = Invoke-It $one @('-Candidate', $Release)
    Check ($run.Code -eq 1 -and (Get-Said $run "    run 7: $($case[2])") -eq 1 -and (Get-Said $run 'reconcile, candidate: 10 runs, 1 wrong') -eq 1) "a backup that is $($case[0]) is counted: $($run.Code)"
}
# (Another entry of the registry is lost by a write that adds the right one.)
$ends = '    $until = [DateTime]::UtcNow' + "`n"
$loses = '    if ($World.Name -eq "candidate" -and $N -eq 7) { $file = Join-Path $World.state "workspaces.json"; $is = [IO.File]::ReadAllText($file); [IO.File]::WriteAllText($file, $is.Replace(''\\p3"'', ''\\p0"'')) }' + "`n"
$one = New-Copy 'loses' $Release ($short + @($ends, ($ends + $loses)))
$run = Invoke-It $one @('-Candidate', $Release)
Check ($run.Code -eq 1 -and (Get-Said $run '    run 7: 1 of the 6 entries from before are changed or gone') -eq 1) "an entry that a write changes beside its own is counted: $($run.Code)"

'== a script that could not notice it, or that counts wrongly, measures nothing'
foreach ($case in @(
        @('blind', '        $run = & $kinds[$kind] $world 9', '        $run = & $kinds[$kind] $world 9; $run.Wrong = @()', 'STOP: control, open --cd: that nothing was written was NOT NOTICED'),
        @('median', '$middle = ($sorted[[int][Math]::Floor(($n - 1) / 2)] + $sorted[[int][Math]::Floor($n / 2)]) / 2', '$middle = $sorted[[int][Math]::Floor($n / 2)]', 'STOP: the figures are not worked out as they should be'),
        @('p95', '[Math]::Ceiling($n * 95 / 100) - 1', '[Math]::Ceiling($n * 95 / 100)', 'STOP: the figures are not worked out as they should be'))) {
    $one = New-Copy $case[0] $Release @($case[1], $case[2])
    $run = Invoke-It $one @('-Candidate', $Release)
    Check ($run.Code -eq 3 -and (Get-Said $run $case[3]) -eq 1) "$($case[0]): it stops: $($run.Code)"
}
# (A program that says 0 and writes nothing in every run.)
$silent = Join-Path $work 'silent'
[void][IO.Directory]::CreateDirectory($silent)
[IO.File]::Copy((Join-Path $Release 'stand-in.exe'), (Join-Path $silent 'ws.exe'))
[IO.File]::Copy((Join-Path $Release 'stand-in.exe'), (Join-Path $silent 'stand-in.exe'))
$is = $text.Replace('@SAYS@', '').Replace('@WS@', (Get-Sum (Join-Path $silent 'ws.exe'))).Replace('@STANDIN@', (Get-Sum (Join-Path $silent 'stand-in.exe'))).Replace('@BUILT@', $Built).Replace('$Runs = 100', '$Runs = 10')
$path = Join-Path $work 'silent.ps1'
[IO.File]::WriteAllText($path, $is)
$run = Invoke-It $path @('-Candidate', $silent)
Check ($run.Code -eq 3 -and (Get-Said $run 'STOP: control, open --cd: a write of the candidate went wrong before') -eq 1) "a program that says 0 and writes nothing never gets as far as a measurement: $($run.Code)"
"$(@(Get-Mine).Count) directories of its own are left on this runner"
if ($script:failures) { "$($script:failures) FAILED"; exit 1 }
'all as expected'
exit 0
