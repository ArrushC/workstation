#Requires -Version 7.0
# Tests scripts/ws-bench.ps1 with real programs standing in for ws, the Python and
# hyperfine, each recording the arguments it was started with (New-ArgvRecorder):
#   the words of a case reach both sides as written, a word beginning `~` included (the
#   script once compared `complete edit <home>/.` and timed `complete edit ~/.`); the
#   command line handed to hyperfine is those same words; a difference in stdout, in
#   stderr or in the exit status stops the case being timed and fails the run, and the
#   compare file says which; CR LF against LF alone does not, and is said; a hyperfine
#   that fails or is not there fails the run.
#   With a real hyperfine on PATH one more case times the recorder and shows that every
#   start of it, the comparison's and hyperfine's, had the same arguments. Without one
#   that case says it was not run.
#   And what the script does so that nothing it starts can take itself to be at a terminal
#   (2026-12-09: a timed Python palette did, on Windows, and opened its picker): every
#   start is told WS_NONINTERACTIVE=1 and given a closed input and a pipe; a start that
#   does not finish is stopped, with what it started, at the deadline; a hyperfine that
#   cannot do this is refused; the caller's environment is left as it was. The stand-in
#   records how it was started and what it would have done; it never opens anything.
# Nothing outside a temporary directory is written, and no real ws, Python or mise is
# started: the script is run with a PATH of the system directory only. pwsh only (the
# script under test requires PowerShell 7); ASCII only.
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'lib\test-helpers.ps1')
$script = Join-Path $PSScriptRoot 'ws-bench.ps1'
$shell = (Get-Process -Id $PID).Path
$realHyperfine = (Get-Command hyperfine -ErrorAction SilentlyContinue | Select-Object -First 1 -ExpandProperty Source)

$tmp = New-TestTempDir 'ws-bench-'
$rec = Join-Path $tmp 'recorded'
$null = New-Item -ItemType Directory -Force -Path $rec
$bin = Join-Path $tmp 'bin dir'                      # a space in the programs' path
$ext = if ($env:OS -eq 'Windows_NT') { '.exe' } else { '' }
$ws = New-ArgvRecorder (Join-Path $bin "ws$ext")
$py = New-ArgvRecorder (Join-Path $bin "py$ext")
$hf = New-ArgvRecorder (Join-Path $bin "hyperfine$ext")
$child = New-ArgvRecorder (Join-Path $bin "child$ext")   # what another stand-in may start
$wsPy = Join-Path $tmp 'ws.py'
New-TestFile $wsPy '# stands in for scripts/ws/ws.py: the recorder named py is the interpreter'
$systemPath = if ($env:OS -eq 'Windows_NT') { Join-Path $env:SystemRoot 'System32' } else { '/usr/bin:/bin' }

# What a hyperfine that can be used says for --help (the stand-in prints it for every call).
$hfHelp = "      --output <WHERE>  null, pipe, inherit`n      --input <WHERE>  null`n"
function Set-Says([string]$Name, [string]$Out = '', [string]$Err = '', [int]$Exit = 0) {
    foreach ($kind in 'stdout', 'stderr', 'exit', 'calls', 'seen', 'probe', 'sleep-from', 'spawn', 'spawn-nowait') { Remove-Item -LiteralPath (Join-Path $rec "$Name.$kind") -ErrorAction SilentlyContinue }
    if ($Name -eq 'hyperfine' -and -not $Out) { $Out = $hfHelp }
    if ($Out) { [System.IO.File]::WriteAllText((Join-Path $rec "$Name.stdout"), $Out) }
    if ($Err) { [System.IO.File]::WriteAllText((Join-Path $rec "$Name.stderr"), $Err) }
    if ($Exit) { [System.IO.File]::WriteAllText((Join-Path $rec "$Name.exit"), "$Exit") }
}
function Get-Calls([string]$Name) {
    $file = Join-Path $rec "$Name.calls"
    @(if (Test-Path -LiteralPath $file) { Get-Content -LiteralPath $file -Encoding UTF8 })
}
# Run the script on $Cases. Returns its exit status, what it wrote, and the compare file.
function Invoke-Bench([string[]]$Cases, [string]$Hyperfine = $hf, [int]$Deadline = 120, [scriptblock]$Before = $null) {
    $out = Join-Path $tmp ("out-" + [guid]::NewGuid().ToString('N').Substring(0, 6))
    if ($Before) { & $Before $out }
    $keep = @{ PATH = $env:PATH; H = $env:WS_BENCH_HYPERFINE; P = $env:WS_BENCH_PYTHON; R = $env:ARGV_RECORDER_DIR }
    try {
        $env:PATH = $systemPath
        $env:WS_BENCH_HYPERFINE = $Hyperfine
        $env:WS_BENCH_PYTHON = $py
        $env:ARGV_RECORDER_DIR = $rec
        # -Command, not -File: -File cannot be given a list for -Case. Every value is a path
        # or a case made here, single-quoted.
        $list = ($Cases | ForEach-Object { "'$_'" }) -join ', '
        # A script that throws ends a `pwsh -File` run with status 1; the same is kept here.
        $command = "try { & '$script' -Label t -Out '$out' -Ws '$ws' -PythonWs '$wsPy' -Runs 2 -Warmup 1 -Deadline $Deadline -Case $list; exit `$LASTEXITCODE } catch { [Console]::Error.WriteLine(`"`$_`"); exit 1 }"
        $said = @(& $shell -NoProfile -Command $command 2>&1 | ForEach-Object { "$_" })
        $code = $LASTEXITCODE
    } finally {
        $env:PATH = $keep.PATH; $env:WS_BENCH_HYPERFINE = $keep.H; $env:WS_BENCH_PYTHON = $keep.P; $env:ARGV_RECORDER_DIR = $keep.R
    }
    $compare = Join-Path $out 't@compare.txt'
    [pscustomobject]@{
        Exit    = $code
        Said    = ($said -join "`n")
        Compare = @(if (Test-Path -LiteralPath $compare) { Get-Content -LiteralPath $compare })
    }
}
# The command lines hyperfine was asked to time for the cases (not the parts).
function Get-Timed { @(Get-Calls 'hyperfine' | Where-Object { $_ -match '\[t@[a-z]+@(ws|python)\]' }) }

Write-Host "ws-bench.ps1 (PowerShell $($PSVersionTable.PSVersion))"

Test-Case 'a word beginning ~ reaches both sides as written, and is what hyperfine is given' {
    Set-Says ws "~/.gitconfig`n"; Set-Says py "~/.gitconfig`n"; Set-Says hyperfine
    $r = Invoke-Bench 'targets|complete edit ~/.'
    Assert ($r.Exit -eq 0) "exit $($r.Exit): $($r.Said)"
    $asked = @(Get-Calls 'ws' | Where-Object { $_ -ne '[--version]' })
    Assert ($asked.Count -eq 1 -and $asked[0] -ceq '[complete][edit][~/.]') "ws was given: $($asked -join ' ; ')"
    $pyAsked = @(Get-Calls 'py' | Where-Object { $_ -ne '[--version]' })
    Assert ($pyAsked.Count -eq 1 -and $pyAsked[0] -ceq "[$wsPy][complete][edit][~/.]") "the Python was given: $($pyAsked -join ' ; ')"
    $timed = Get-Timed
    Assert ($timed.Count -eq 2) "hyperfine was started for the cases $($timed.Count) time(s): $($timed -join ' ; ')"
    Assert ($timed[0].EndsWith("[t@targets@ws][`"$ws`" complete edit ~/.]")) "timed for ws: $($timed[0])"
    Assert ($timed[1].EndsWith("[t@targets@python][`"$py`" `"$wsPy`" complete edit ~/.]")) "timed for the Python: $($timed[1])"
    Assert ($r.Compare.Count -eq 1 -and $r.Compare[0] -match 'output, stderr and status: same$') "compare: $($r.Compare -join ' ; ')"
}

Test-Case 'an empty answer and several words are compared as given' {
    Set-Says ws; Set-Says py; Set-Says hyperfine
    $r = Invoke-Bench 'option|complete reconcile --'
    Assert ($r.Exit -eq 0) "exit $($r.Exit): $($r.Said)"
    Assert ((Get-Calls 'ws') -ccontains '[complete][reconcile][--]') "ws was given: $((Get-Calls 'ws') -join ' ; ')"
}

Test-Case 'stdout that differs is not timed, and the run fails' {
    Set-Says ws "one`n"; Set-Says py "two`n"; Set-Says hyperfine
    $r = Invoke-Bench 'static|complete re'
    Assert ($r.Exit -eq 1) "exit $($r.Exit): $($r.Said)"
    Assert ($r.Compare[0] -match 'DIFFERENT \[stdout\] \(not timed\)$') "compare: $($r.Compare -join ' ; ')"
    Assert (@(Get-Timed).Count -eq 0) "hyperfine timed it anyway: $((Get-Timed) -join ' ; ')"
    Assert ($r.Said -match "two sides differ") "said: $($r.Said)"
}

Test-Case 'stderr that differs is not timed, though stdout and the status agree' {
    Set-Says ws "one`n"; Set-Says py "one`n" -Err "a warning`n"; Set-Says hyperfine
    $r = Invoke-Bench 'static|complete re'
    Assert ($r.Exit -eq 1) "exit $($r.Exit): $($r.Said)"
    Assert ($r.Compare[0] -match 'DIFFERENT \[stderr\] \(not timed\)$') "compare: $($r.Compare -join ' ; ')"
    Assert (@(Get-Timed).Count -eq 0) 'hyperfine timed it anyway'
}

Test-Case 'an exit status that differs is not timed' {
    Set-Says ws "one`n" -Exit 2; Set-Says py "one`n"; Set-Says hyperfine
    $r = Invoke-Bench 'static|complete re'
    Assert ($r.Exit -eq 1) "exit $($r.Exit): $($r.Said)"
    Assert ($r.Compare[0] -match 'ws exit=2.*python exit=0.*DIFFERENT \[exit status\] \(not timed\)$') "compare: $($r.Compare -join ' ; ')"
    Assert (@(Get-Timed).Count -eq 0) 'hyperfine timed it anyway'
}

Test-Case 'the same failing status and the same stderr on both sides are one workload' {
    Set-Says ws "one`n" -Err "ws: said`n" -Exit 2; Set-Says py "one`n" -Err "ws: said`n" -Exit 2; Set-Says hyperfine
    $r = Invoke-Bench 'static|complete re'
    Assert ($r.Exit -eq 0) "exit $($r.Exit): $($r.Said)"
    Assert (@(Get-Timed).Count -eq 2) "timed: $(@(Get-Timed).Count)"
}

Test-Case 'CR LF against LF is the same text, is timed, and is said' {
    Set-Says ws "reconcile`nrecord`n" -Err "note`n"; Set-Says py "reconcile`r`nrecord`r`n" -Err "note`r`n"; Set-Says hyperfine
    $r = Invoke-Bench 'static|complete re'
    Assert ($r.Exit -eq 0) "exit $($r.Exit): $($r.Said)"
    Assert ($r.Compare[0] -match 'status: same \(line endings differ\)$') "compare: $($r.Compare -join ' ; ')"
    Assert (@(Get-Timed).Count -eq 2) "timed: $(@(Get-Timed).Count)"
}

Test-Case 'only line endings are excused: a lone CR, a missing last newline or a space are differences' {
    foreach ($other in "reconcile`rrecord`n", "reconcile`nrecord", "reconcile `nrecord`n") {
        Set-Says ws "reconcile`nrecord`n"; Set-Says py $other; Set-Says hyperfine
        $r = Invoke-Bench 'static|complete re'
        Assert ($r.Exit -eq 1 -and $r.Compare[0] -match 'DIFFERENT \[stdout\]') "not refused: $($other | ConvertTo-Json): $($r.Compare -join ' ; ')"
    }
}

Test-Case 'each differing case gets its own line, and the run fails' {
    Set-Says ws "one`n"; Set-Says py "one`n" -Exit 1; Set-Says hyperfine
    $r = Invoke-Bench 'a|complete re', 'b|complete op'
    Assert ($r.Exit -eq 1) "exit $($r.Exit)"
    Assert ($r.Compare.Count -eq 2) "compare lines: $($r.Compare.Count)"
}

Test-Case 'a path hyperfine would read as another path is refused before anything runs' {
    Set-Says ws "one`n"; Set-Says py "one`n"; Set-Says hyperfine
    $keep = $wsPy
    try {
        $script:wsPy = "$tmp$([System.IO.Path]::DirectorySeparatorChar)a\\b.py"   # a doubled backslash, as a UNC path has
        $wsPy = $script:wsPy
        $r = Invoke-Bench 'static|complete re'
    } finally { $script:wsPy = $keep; $wsPy = $keep }
    Assert ($r.Exit -ne 0) "exit $($r.Exit): $($r.Said)"
    Assert ($r.Said -match 'cannot be handed to hyperfine unchanged') "said: $($r.Said)"
    Assert (@(Get-Timed).Count -eq 0) 'something was timed'
}

Test-Case 'a workspace command is timed only among stand-ins: refused before anything is started' {
    Set-Says ws "one`n"; Set-Says py "one`n"; Set-Says hyperfine
    foreach ($case in 'list|open --list', 'r|resume --list', 'p|open --preview x') {
        $r = Invoke-Bench $case
        Assert ($r.Exit -ne 0) "$case was run: exit $($r.Exit)"
        Assert ($r.Said -match 'is a workspace command: it is timed only among stand-ins') "said: $($r.Said)"
        Assert (@(Get-Calls 'ws').Count -eq 0 -and @(Get-Calls 'hyperfine').Count -eq 0) "${case}: something was started"
    }
    # A word that only contains the name is no workspace command.
    $r = Invoke-Bench 'static|complete open'
    Assert ($r.Exit -eq 0) "exit $($r.Exit): $($r.Said)"
}

Test-Case 'a case that starts a workload is timed only with a scratch state directory and among stand-ins' {
    Set-Says ws "one`n"; Set-Says py "one`n"; Set-Says hyperfine
    $kept = $env:WS_STATE_DIR
    try {
        $env:WS_STATE_DIR = $null
        foreach ($case in 'w|runs start -- true', 'w|runs rerun latest', 'w|bench run true') {
            $r = Invoke-Bench $case
            Assert ($r.Exit -ne 0) "$case was run: exit $($r.Exit)"
            Assert ($r.Said -match 'starts a workload and writes a record') "said: $($r.Said)"
            Assert (@(Get-Calls 'ws').Count -eq 0 -and @(Get-Calls 'hyperfine').Count -eq 0) "${case}: something was started"
        }
    } finally { $env:WS_STATE_DIR = $kept }
    $r = Invoke-Bench 'l|runs list'
    Assert ($r.Exit -eq 0) "exit $($r.Exit): $($r.Said)"
}

Test-Case 'a case of backup, services or debug is timed only among stand-ins, with scratch directories and no tool setting' {
    Set-Says ws "one`n"; Set-Says py "one`n"; Set-Says hyperfine
    $kept = @{ S = $env:WS_STATE_DIR; C = $env:WS_CONFIG_DIR; P = $env:RESTIC_PASSWORD }
    $state = Join-Path $tmp 'scratch-state'; $cfg = Join-Path $tmp 'scratch-cfg'
    $null = New-Item -ItemType Directory -Force -Path $state, $cfg
    try {
        foreach ($case in 'b|backup snapshots', 's|services', 'd|debug record -- true') {
            $env:WS_STATE_DIR = $null; $env:WS_CONFIG_DIR = $null
            $r = Invoke-Bench $case
            Assert ($r.Exit -ne 0) "$case was run: exit $($r.Exit)"
            Assert ($r.Said -match 'starts restic, process-compose or rr: it is timed only with a scratch state and configuration directory') "said: $($r.Said)"
            $env:WS_STATE_DIR = $state; $env:WS_CONFIG_DIR = $cfg; $env:RESTIC_PASSWORD = 'x'
            $r = Invoke-Bench $case
            Assert ($r.Exit -ne 0) "$case was run with a restic setting: exit $($r.Exit)"
            Assert ($r.Said -match 'RESTIC_PASSWORD is set: no setting of theirs may reach a measurement') "said: $($r.Said)"
            $env:RESTIC_PASSWORD = $null
            $r = Invoke-Bench $case
            Assert ($r.Exit -ne 0) "$case was run with no stand-ins: exit $($r.Exit)"
            Assert ($r.Said -match 'timed only among stand-ins') "said: $($r.Said)"
            Assert (@(Get-Calls 'ws').Count -eq 0 -and @(Get-Calls 'hyperfine').Count -eq 0) "${case}: something was started"
        }
        $r = Invoke-Bench 'c|backup config'
        Assert ($r.Exit -ne 0 -and $r.Said -match 'opens an editor: it is never timed') "said: $($r.Said)"
    } finally { $env:WS_STATE_DIR = $kept.S; $env:WS_CONFIG_DIR = $kept.C; $env:RESTIC_PASSWORD = $kept.P }
}

Test-Case 'a hyperfine that fails fails the run and is named' {
    Set-Says ws "one`n"; Set-Says py "one`n"; Set-Says hyperfine -Exit 3
    $r = Invoke-Bench 'static|complete re'
    Assert ($r.Exit -eq 1) "exit $($r.Exit): $($r.Said)"
    Assert ($r.Said -match 'hyperfine failed for t@static@ws') "said: $($r.Said)"
    Assert ($r.Said -notmatch 'ws-bench: t written') "it reported success: $($r.Said)"
}

Test-Case 'a hyperfine that is not there fails the run' {
    Set-Says ws "one`n"; Set-Says py "one`n"
    $r = Invoke-Bench 'static|complete re' -Hyperfine (Join-Path $bin 'no-such-hyperfine')
    Assert ($r.Exit -ne 0) "exit $($r.Exit): $($r.Said)"
    Assert ($r.Said -notmatch 'ws-bench: t written') "it reported success: $($r.Said)"
}

Test-Case 'the recorder loses no call when many are started at the same moment' {
    # Two mise listings are started together by ws; a stand-in that recorded by a plain
    # append to one file could lose a line or fail. Twelve at once, each must be there.
    Set-Says ws
    $keep = $env:ARGV_RECORDER_DIR
    try {
        $env:ARGV_RECORDER_DIR = $rec
        $quiet = if ($env:OS -eq 'Windows_NT') { @{ WindowStyle = 'Hidden' } } else { @{} }
        $started = 1..12 | ForEach-Object { Start-Process -FilePath $ws -ArgumentList "call-$_" -PassThru @quiet }
        $started | ForEach-Object { $_.WaitForExit() }
    } finally { $env:ARGV_RECORDER_DIR = $keep }
    $calls = @(Get-Calls 'ws' | Sort-Object)
    $want = @(1..12 | ForEach-Object { "[call-$_]" } | Sort-Object)
    Assert (($calls -join ',') -ceq ($want -join ',')) "recorded: $($calls -join ' ')"
    Assert (@($started | Where-Object { $_.ExitCode -ne 0 }).Count -eq 0) 'a recorder failed'
}

function Get-Seen([string]$Name) {
    $file = Join-Path $rec "$Name.seen"
    @(if (Test-Path -LiteralPath $file) { Get-Content -LiteralPath $file -Encoding UTF8 })
}
function Set-Probe([string[]]$Names) { foreach ($n in $Names) { New-TestFile (Join-Path $rec "$n.probe") 'x' } }
function Test-Running([string]$SeenLine) {
    if ($SeenLine -notmatch 'pid=(\d+)$') { return $false }
    [bool](Get-Process -Id ([int]$Matches[1]) -ErrorAction SilentlyContinue)
}

Test-Case 'every start for the comparison is told it has nobody to ask, with its input closed and its output on a pipe' {
    Set-Says ws "one`n"; Set-Says py "one`n"; Set-Says hyperfine; Set-Probe ws, py, hyperfine
    $r = Invoke-Bench 'static|complete re'
    Assert ($r.Exit -eq 0) "exit $($r.Exit): $($r.Said)"
    foreach ($name in 'ws', 'py', 'hyperfine') {
        $seen = Get-Seen $name
        Assert ($seen.Count -ge 2) "$name was started $($seen.Count) time(s)"
        $odd = @($seen | Where-Object { $_ -notmatch '^noninteractive=\[1\] stdin=pipe stdout=pipe picker=no ' })
        Assert ($odd.Count -eq 0) "$name was started otherwise: $($odd -join ' ; ')"
    }
}

Test-Case 'hyperfine is told to close the input and read the output from a pipe, for every case and part' {
    Set-Says ws "one`n"; Set-Says py "one`n"; Set-Says hyperfine
    $r = Invoke-Bench 'static|complete re'
    Assert ($r.Exit -eq 0) "exit $($r.Exit): $($r.Said)"
    $timing = @(Get-Calls 'hyperfine' | Where-Object { $_ -match '\[--command-name\]' })
    Assert ($timing.Count -ge 3) "hyperfine was started to time $($timing.Count) thing(s)"
    $odd = @($timing | Where-Object { $_ -notmatch '\[--input\]\[null\]\[--output\]\[pipe\]' })
    Assert ($odd.Count -eq 0) "without them: $($odd -join ' ; ')"
}

Test-Case 'a hyperfine that cannot give a program a pipe is refused, and nothing is timed' {
    Set-Says ws "one`n"; Set-Says py "one`n"; Set-Says hyperfine "      --shell <SHELL>`n"
    $r = Invoke-Bench 'static|complete re'
    Assert ($r.Exit -ne 0) "exit $($r.Exit): $($r.Said)"
    Assert ($r.Said -match 'cannot send a program''s output to a pipe') "said: $($r.Said)"
    Assert (@(Get-Calls 'hyperfine' | Where-Object { $_ -match '\[--command-name\]' }).Count -eq 0) 'something was timed'
    Assert (@(Get-Calls 'ws' | Where-Object { $_ -ne '[--version]' }).Count -eq 0) 'a case was started'
}

Test-Case 'a hyperfine that cannot close a program''s input is refused too' {
    Set-Says ws "one`n"; Set-Says py "one`n"; Set-Says hyperfine "      --output <WHERE>  null, pipe, inherit`n"
    $r = Invoke-Bench 'static|complete re'
    Assert ($r.Exit -ne 0) "exit $($r.Exit): $($r.Said)"
    Assert ($r.Said -match 'cannot close a program''s input') "said: $($r.Said)"
    Assert (@(Get-Calls 'hyperfine' | Where-Object { $_ -match '\[--command-name\]' }).Count -eq 0) 'something was timed'
}

Test-Case 'a start that does not finish is stopped at the deadline, the run fails and says which' {
    # The stand-in for hyperfine answers --help and --version, then waits two minutes at
    # its third start (the first thing timed).
    Set-Says ws "one`n"; Set-Says py "one`n"; Set-Says hyperfine; Set-Probe hyperfine
    New-TestFile (Join-Path $rec 'hyperfine.sleep-from') '3 120'
    $watch = [System.Diagnostics.Stopwatch]::StartNew()
    $r = Invoke-Bench 'static|complete re' -Deadline 3
    $watch.Stop()
    Assert ($r.Exit -eq 1) "exit $($r.Exit): $($r.Said)"
    Assert ($watch.Elapsed.TotalSeconds -lt 45) "it took $([int]$watch.Elapsed.TotalSeconds) s"
    Assert ($r.Said -match 't@part@ws-starts: not finished within 3 s') "said: $($r.Said)"
    Assert ($r.Said -match 'every process found under it have ended') "it did not say the stop was checked: $($r.Said)"
    Assert ($r.Said -notmatch 'ws-bench: t written') "it reported success: $($r.Said)"
    $seen = Get-Seen 'hyperfine'
    # --help, --version, the first thing timed: and the run ends there.
    Assert ($seen.Count -eq 3) "hyperfine was started $($seen.Count) time(s), not 3: something was started after the one that did not finish"
    Assert (@(Get-Calls 'ws').Count -eq 1) "ws was started $(@(Get-Calls 'ws').Count) time(s): the comparison ran after the run should have ended"
    $left = @($seen | Where-Object { Test-Running $_ })
    Assert ($left.Count -eq 0) "still running: $($left -join ' ; ')"
}

Test-Case 'a case whose own program does not finish ends the run: nothing is started after it' {
    Set-Says ws "one`n"; Set-Says py "one`n"; Set-Says hyperfine; Set-Probe ws
    New-TestFile (Join-Path $rec 'ws.sleep-from') '2 120'     # --version answers; the first case waits
    $r = Invoke-Bench 'static|complete re', 'second|complete op' -Deadline 3
    Assert ($r.Exit -eq 1) "exit $($r.Exit): $($r.Said)"
    Assert ($r.Compare.Count -eq 1 -and $r.Compare[0] -match '^static@ws\.compare: not finished within 3 s; the run ended there$') "compare: $($r.Compare -join ' ; ')"
    Assert (@(Get-Timed).Count -eq 0) 'something was timed anyway'
    $calls = @(Get-Calls 'ws')
    Assert ($calls.Count -eq 2 -and $calls[1] -eq '[complete][re]') "ws was started after the start that did not finish: $($calls -join ' ; ')"
    Assert (@(Get-Calls 'py' | Where-Object { $_ -match 'complete' }).Count -eq 0) 'the Python side was started after it'
    Assert (@(Get-Seen 'ws' | Where-Object { Test-Running $_ }).Count -eq 0) 'the program is still running'
}

Test-Case 'the run ends at the deadline whether or not the record of it could be written' {
    Set-Says ws "one`n"; Set-Says py "one`n"; Set-Says hyperfine; Set-Probe ws
    New-TestFile (Join-Path $rec 'ws.sleep-from') '2 120'
    # The record's name is taken by a directory in the directory the run will write to.
    $r = Invoke-Bench 'static|complete re', 'second|complete op' -Deadline 3 -Before { param($out) New-Item -ItemType Directory -Force -Path (Join-Path $out 't@static@ws.compare.timeout') | Out-Null }
    Assert ($r.Exit -eq 1) "exit $($r.Exit): $($r.Said)"
    Assert ($r.Said -match 'the record could not be written') "said: $($r.Said)"
    Assert ($r.Said -match '(?m)^  not finished after 3 s') "the record was not said instead: $($r.Said)"
    Assert (@(Get-Calls 'ws').Count -eq 2) "ws was started $(@(Get-Calls 'ws').Count) time(s): something ran after the deadline"
    Assert (@(Get-Timed).Count -eq 0) 'something was timed anyway'
    Assert (@(Get-Seen 'ws' | Where-Object { Test-Running $_ }).Count -eq 0) 'the program is still running'
}

Test-Case 'a found process is stopped only through a handle to the same process, and the stop is checked' {
    # The script's own function, taken from its text (the script cannot be loaded without
    # running it), given "found" processes of this test's making.
    $ast = [System.Management.Automation.Language.Parser]::ParseFile($script, [ref]$null, [ref]$null)
    $fn = $ast.FindAll({ param($n) $n -is [System.Management.Automation.Language.FunctionDefinitionAst] -and $n.Name -eq 'Stop-Found' }, $false) | Select-Object -First 1
    Assert ($null -ne $fn) 'ws-bench.ps1 has no Stop-Found'
    . ([scriptblock]::Create($fn.Extent.Text))
    Set-Says ws; New-TestFile (Join-Path $rec 'ws.sleep-from') '1 120'
    $start = { $i = [System.Diagnostics.ProcessStartInfo]::new($ws); $i.UseShellExecute = $false; $i.RedirectStandardOutput = $true; $i.RedirectStandardError = $true; $i.Environment['ARGV_RECORDER_DIR'] = $rec; [System.Diagnostics.Process]::Start($i) }
    $root = & $start; $same = & $start; $other = & $start; $ended = & $start
    try {
        $ended.Kill(); $null = $ended.WaitForExit(5000)
        $tree = @(
            [pscustomobject]@{ Id = $same.Id; Born = $same.StartTime; Text = 'the same process' }
            # This id, as found an hour ago: the process that has it now is another one.
            [pscustomobject]@{ Id = $other.Id; Born = $other.StartTime.AddHours(-1); Text = 'an id that has passed on' }
            [pscustomobject]@{ Id = $ended.Id; Born = $ended.StartTime; Text = 'one that has ended' }
            [pscustomobject]@{ Id = $PID; Born = (Get-Process -Id $PID).StartTime; Text = 'this test' }
        )
        $left = Stop-Found $root $tree
        Assert ($left.Count -eq 0) "not accounted for: $($left -join ' ; ')"
        Assert ($root.HasExited) 'the start itself was not stopped'
        Assert ($same.HasExited) 'the process that was found was not stopped'
        Assert (-not $other.HasExited) 'a process that only has the id of one that was found was stopped'
        # One whose identity cannot be checked is not signalled, and is said.
        $left = Stop-Found $root @([pscustomobject]@{ Id = $other.Id; Born = $null; Text = 'no creation time' })
        Assert (-not $other.HasExited) 'a process that could not be checked was stopped'
        Assert ($left.Count -eq 1 -and $left[0] -match 'could not be checked') "it was not said: $($left -join ' ; ')"
    } finally {
        foreach ($p in $root, $same, $other, $ended) { try { if (-not $p.HasExited) { $p.Kill() } } catch { $null = $_ }; $p.Dispose() }
    }
}

Test-Case 'what a started program starts in turn is told the same: a forwarded command''s Python' {
    Set-Says ws "one`n"; Set-Says py "one`n"; Set-Says hyperfine; Set-Says child; Set-Probe child
    New-TestFile (Join-Path $rec 'ws.spawn') $child
    $r = Invoke-Bench 'static|complete re'
    Assert ($r.Exit -eq 0) "exit $($r.Exit): $($r.Said)"
    $seen = Get-Seen 'child'
    Assert ($seen.Count -ge 2) "the program under ws was started $($seen.Count) time(s)"
    $odd = @($seen | Where-Object { $_ -notmatch '^noninteractive=\[1\] stdin=pipe stdout=pipe picker=no ' })
    Assert ($odd.Count -eq 0) "it was started otherwise: $($odd -join ' ; ')"
}

Test-Case 'a stopped start takes what it started with it' {
    # hyperfine's stand-in starts a program and waits for it; from its third start that
    # program waits two minutes. Both must be gone at the deadline, not only the first.
    Set-Says ws "one`n"; Set-Says py "one`n"; Set-Says hyperfine; Set-Says child; Set-Probe child, hyperfine
    New-TestFile (Join-Path $rec 'hyperfine.spawn') $child
    New-TestFile (Join-Path $rec 'child.sleep-from') '3 120'
    $watch = [System.Diagnostics.Stopwatch]::StartNew()
    $r = Invoke-Bench 'static|complete re' -Deadline 3
    $watch.Stop()
    Assert ($r.Exit -eq 1) "exit $($r.Exit): $($r.Said)"
    Assert ($watch.Elapsed.TotalSeconds -lt 60) "it took $([int]$watch.Elapsed.TotalSeconds) s"
    Start-Sleep -Milliseconds 500
    $left = @((Get-Seen 'child') + (Get-Seen 'hyperfine') | Where-Object { Test-Running $_ })
    Assert ($left.Count -eq 0) "still running: $($left -join ' ; ')"
    $record = Get-ChildItem -LiteralPath $tmp -Recurse -Filter '*.timeout' | Sort-Object LastWriteTime | Select-Object -Last 1
    Assert ($record -and (Get-Content -LiteralPath $record.FullName -Raw) -match 'child') "the record does not name what was under it: $($record.FullName)"
}

Test-Case 'a program that ends while something it started still holds its output has not finished' {
    # ws's stand-in starts a program that waits two minutes and ends at once itself: its
    # exit is seen, its output never closes. The deadline covers that too.
    Set-Says ws "one`n"; Set-Says py "one`n"; Set-Says hyperfine; Set-Says child; Set-Probe child
    New-TestFile (Join-Path $rec 'child.sleep-from') '2 120'       # the start under `ws --version` is quick; the case's waits
    New-TestFile (Join-Path $rec 'ws.spawn') $child
    New-TestFile (Join-Path $rec 'ws.spawn-nowait') 'x'
    $watch = [System.Diagnostics.Stopwatch]::StartNew()
    $r = Invoke-Bench 'static|complete re' -Deadline 4
    $watch.Stop()
    Assert ($r.Exit -eq 1) "exit $($r.Exit): $($r.Said)"
    Assert ($watch.Elapsed.TotalSeconds -lt 60) "it took $([int]$watch.Elapsed.TotalSeconds) s"
    Assert ($r.Compare.Count -eq 1 -and $r.Compare[0] -match '^static@ws\.compare: ended, but something it started still holds its output within 4 s; the run ended there$') "compare: $($r.Compare -join ' ; ')"
    if ($env:OS -eq 'Windows_NT') {
        # Found by its parent's id, which Windows keeps after the parent has ended.
        Start-Sleep -Milliseconds 500
        $left = @(Get-Seen 'child' | Where-Object { Test-Running $_ })
        Assert ($left.Count -eq 0) "what it started is still running: $($left -join ' ; ')"
    } else {
        Get-Seen 'child' | ForEach-Object { if ($_ -match 'pid=(\d+)$') { Stop-Process -Id ([int]$Matches[1]) -Force -ErrorAction SilentlyContinue } }
    }
}

Test-Case 'a version that is never answered fails the run' {
    Set-Says ws "one`n"; Set-Says py "one`n"; Set-Says hyperfine; Set-Probe ws
    New-TestFile (Join-Path $rec 'ws.sleep-from') '1 120'
    $r = Invoke-Bench 'static|complete re' -Deadline 2
    Assert ($r.Exit -eq 1) "exit $($r.Exit): $($r.Said)"
    Assert ($r.Said -notmatch 'ws-bench: t written') "it reported success: $($r.Said)"
    Assert (@(Get-Seen 'ws' | Where-Object { Test-Running $_ }).Count -eq 0) 'still running'
    Assert (@(Get-Calls 'ws').Count -eq 1) 'ws was started again after its version was never answered'
    Assert (@(Get-Calls 'hyperfine' | Where-Object { $_ -match '--runs' }).Count -eq 0) 'something was timed after it'
}

Test-Case 'the caller''s environment is as it was afterwards' {
    Set-Says ws "one`n"; Set-Says py "one`n"; Set-Says hyperfine
    $out = Join-Path $tmp 'out-inprocess'
    $keep = @{ PATH = $env:PATH; H = $env:WS_BENCH_HYPERFINE; P = $env:WS_BENCH_PYTHON; R = $env:ARGV_RECORDER_DIR; N = $env:WS_NONINTERACTIVE }
    try {
        $env:PATH = $systemPath; $env:WS_BENCH_HYPERFINE = $hf; $env:WS_BENCH_PYTHON = $py; $env:ARGV_RECORDER_DIR = $rec
        foreach ($before in $null, '0') {
            if ($null -eq $before) { Remove-Item Env:WS_NONINTERACTIVE -ErrorAction SilentlyContinue } else { $env:WS_NONINTERACTIVE = $before }
            $null = & $script -Label t -Out $out -Ws $ws -PythonWs $wsPy -Runs 2 -Warmup 1 -Case 'static|complete re'
            Assert ($env:WS_NONINTERACTIVE -ceq $before) "WS_NONINTERACTIVE was '$before' and is '$($env:WS_NONINTERACTIVE)'"
        }
    } finally {
        $env:PATH = $keep.PATH; $env:WS_BENCH_HYPERFINE = $keep.H; $env:WS_BENCH_PYTHON = $keep.P; $env:ARGV_RECORDER_DIR = $keep.R
        if ($null -eq $keep.N) { Remove-Item Env:WS_NONINTERACTIVE -ErrorAction SilentlyContinue } else { $env:WS_NONINTERACTIVE = $keep.N }
    }
}

if ($realHyperfine) {
    Test-Case 'with the real hyperfine, as this script once ran it: on Windows the program is given the null device and takes it for a terminal' {
        # The conditions of 2026-12-09, with a stand-in that only records what it would do:
        # hyperfine's own defaults, and nothing said about a person.
        Set-Says ws "one`n"; Set-Probe ws
        $keep = @{ R = $env:ARGV_RECORDER_DIR; N = $env:WS_NONINTERACTIVE }
        try {
            $env:ARGV_RECORDER_DIR = $rec; Remove-Item Env:WS_NONINTERACTIVE -ErrorAction SilentlyContinue
            $null = & $realHyperfine -N --warmup 0 --runs 2 "`"$ws`" complete re" 2>&1
        } finally {
            $env:ARGV_RECORDER_DIR = $keep.R
            if ($null -ne $keep.N) { $env:WS_NONINTERACTIVE = $keep.N }
        }
        $seen = Get-Seen 'ws'
        Assert ($seen.Count -ge 2) "started $($seen.Count) time(s)"
        if ($env:OS -eq 'Windows_NT') {
            $would = @($seen | Where-Object { $_ -match '^noninteractive=\[\] stdin=char stdout=char picker=would ' })
            Assert ($would.Count -eq $seen.Count) "not reproduced: $($seen -join ' ; ')"
        } else {
            # Elsewhere the null device is not a terminal to anybody: nothing to reproduce.
            Assert (@($seen | Where-Object { $_ -match 'picker=would' }).Count -eq 0) "unexpected: $($seen -join ' ; ')"
        }
    }

    Test-Case 'with the real hyperfine, as the script runs it now: every timed start is told it has nobody to ask and is given a pipe' {
        Set-Says ws "one`n"; Set-Says py "one`n"; Set-Probe ws, py
        $r = Invoke-Bench 'static|complete re' -Hyperfine $realHyperfine
        Assert ($r.Exit -eq 0) "exit $($r.Exit): $($r.Said)"
        foreach ($name in 'ws', 'py') {
            $seen = Get-Seen $name
            # --version, the comparison, then hyperfine's warm-up and two runs.
            Assert ($seen.Count -ge 5) "$name was started $($seen.Count) time(s)"
            $odd = @($seen | Where-Object { $_ -notmatch '^noninteractive=\[1\] stdin=(pipe|char|other|null) stdout=pipe picker=no ' })
            Assert ($odd.Count -eq 0) "$name was started otherwise: $($odd -join ' ; ')"
        }
    }

    Test-Case 'with the real hyperfine: a timed program that does not finish is stopped with hyperfine at the deadline' {
        Set-Says ws "one`n"; Set-Says py "one`n"; Set-Probe ws
        New-TestFile (Join-Path $rec 'ws.sleep-from') '3 120'    # --version, the comparison, then the first timed start waits
        $watch = [System.Diagnostics.Stopwatch]::StartNew()
        $r = Invoke-Bench 'static|complete re' -Hyperfine $realHyperfine -Deadline 4
        $watch.Stop()
        Assert ($r.Exit -eq 1) "exit $($r.Exit): $($r.Said)"
        Assert ($watch.Elapsed.TotalSeconds -lt 60) "it took $([int]$watch.Elapsed.TotalSeconds) s"
        Assert ($r.Said -match 't@part@ws-starts: not finished within 4 s') "said: $($r.Said)"
        Assert ($r.Said -match 'every process found under it have ended') "it did not say the stop was checked: $($r.Said)"
        Assert (@(Get-Calls 'ws' | Where-Object { $_ -match 'complete' }).Count -eq 0) 'a case was compared after the run should have ended'
        Start-Sleep -Milliseconds 500
        $left = @(Get-Seen 'ws' | Where-Object { Test-Running $_ })
        Assert ($left.Count -eq 0) "the timed program is still running: $($left -join ' ; ')"
    }

    Test-Case 'with the real hyperfine: what a timed program starts in turn is told the same and given the same pipe' {
        Set-Says ws "one`n"; Set-Says py "one`n"; Set-Says child; Set-Probe child
        New-TestFile (Join-Path $rec 'ws.spawn') $child
        $r = Invoke-Bench 'static|complete re' -Hyperfine $realHyperfine
        Assert ($r.Exit -eq 0) "exit $($r.Exit): $($r.Said)"
        $seen = Get-Seen 'child'
        Assert ($seen.Count -ge 5) "the program under ws was started $($seen.Count) time(s)"
        $odd = @($seen | Where-Object { $_ -notmatch '^noninteractive=\[1\] stdin=(pipe|char|other|null) stdout=pipe picker=no ' })
        Assert ($odd.Count -eq 0) "it was started otherwise: $($odd -join ' ; ')"
    }

    Test-Case 'with the real hyperfine: every start, compared or timed, had the same arguments' {
        Set-Says ws "~/.gitconfig`n"; Set-Says py "~/.gitconfig`r`n"
        $r = Invoke-Bench 'targets|complete edit ~/.' -Hyperfine $realHyperfine
        Assert ($r.Exit -eq 0) "exit $($r.Exit): $($r.Said)"
        $asked = @(Get-Calls 'ws' | Where-Object { $_ -ne '[--version]' })
        # Once to compare, then hyperfine's warm-up and two runs (and any start it adds).
        Assert ($asked.Count -ge 4) "ws was started $($asked.Count) time(s)"
        Assert (@($asked | Sort-Object -Unique).Count -eq 1 -and $asked[0] -ceq '[complete][edit][~/.]') "ws was given: $(($asked | Sort-Object -Unique) -join ' ; ')"
        $pyAsked = @(Get-Calls 'py' | Where-Object { $_ -notin '[--version]', '[-c][pass]' })
        Assert ($pyAsked.Count -ge 4 -and @($pyAsked | Sort-Object -Unique).Count -eq 1 -and $pyAsked[0] -ceq "[$wsPy][complete][edit][~/.]") "the Python was given: $(($pyAsked | Sort-Object -Unique) -join ' ; ')"
    }
} elseif ($env:WS_BENCH_TEST_NEEDS_HYPERFINE) {
    Test-Case 'the real hyperfine is here, as this run was told it must be' { Assert $false 'no hyperfine on PATH' }
} else {
    Write-Host '  --    with the real hyperfine: not run (no hyperfine on PATH); the stand-in cases above hold the command line'
}

Remove-Item -LiteralPath $tmp -Recurse -Force -ErrorAction SilentlyContinue
Complete-Test 'ws-bench.ps1'
