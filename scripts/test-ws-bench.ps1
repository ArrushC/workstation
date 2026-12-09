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
$wsPy = Join-Path $tmp 'ws.py'
New-TestFile $wsPy '# stands in for scripts/ws/ws.py: the recorder named py is the interpreter'
$systemPath = if ($env:OS -eq 'Windows_NT') { Join-Path $env:SystemRoot 'System32' } else { '/usr/bin:/bin' }

function Set-Says([string]$Name, [string]$Out = '', [string]$Err = '', [int]$Exit = 0) {
    foreach ($kind in 'stdout', 'stderr', 'exit', 'calls') { Remove-Item -LiteralPath (Join-Path $rec "$Name.$kind") -ErrorAction SilentlyContinue }
    if ($Out) { [System.IO.File]::WriteAllText((Join-Path $rec "$Name.stdout"), $Out) }
    if ($Err) { [System.IO.File]::WriteAllText((Join-Path $rec "$Name.stderr"), $Err) }
    if ($Exit) { [System.IO.File]::WriteAllText((Join-Path $rec "$Name.exit"), "$Exit") }
}
function Get-Calls([string]$Name) {
    $file = Join-Path $rec "$Name.calls"
    @(if (Test-Path -LiteralPath $file) { Get-Content -LiteralPath $file -Encoding UTF8 })
}
# Run the script on $Cases. Returns its exit status, what it wrote, and the compare file.
function Invoke-Bench([string[]]$Cases, [string]$Hyperfine = $hf) {
    $out = Join-Path $tmp ("out-" + [guid]::NewGuid().ToString('N').Substring(0, 6))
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
        $command = "try { & '$script' -Label t -Out '$out' -Ws '$ws' -PythonWs '$wsPy' -Runs 2 -Warmup 1 -Case $list; exit `$LASTEXITCODE } catch { [Console]::Error.WriteLine(`"`$_`"); exit 1 }"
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

if ($realHyperfine) {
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
} else {
    Write-Host '  --    with the real hyperfine: not run (no hyperfine on PATH); the stand-in cases above hold the command line'
}

Remove-Item -LiteralPath $tmp -Recurse -Force -ErrorAction SilentlyContinue
Complete-Test 'ws-bench.ps1'
