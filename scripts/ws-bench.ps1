#Requires -Version 7.0
<#
.SYNOPSIS
    Time ws commands on Windows the way scripts/ws-bench.sh does on Linux.
.DESCRIPTION
    ws-bench.ps1 -Label <name> -Out <dir> [-Ws <ws.exe>] [-PythonWs <ws.py>] [-Runs N]
                 [-Warmup N] [-Deadline SECONDS] -Case 'case-name|ws arguments', ...

    For each case, with hyperfine and no shell in between:
      <label>@<case>@ws       the binary, as the profile's ws function starts it
      <label>@<case>@python   the Python started directly (only with -PythonWs, and only
                              meaningful for a command the Python still has)
    and once per run the parts: the binary starting, mise starting, mise finding Python,
    mise's dotfile status, the interpreter starting.

    It measures and changes nothing; everything it writes is under -Out. Give it read-only
    commands and a copy of the state (WS_STATE_DIR) on a real host.

    Before timing a case it runs each side once, started as a process with exactly the
    case's words as its arguments: not through PowerShell's `&`, which rewrites a word
    beginning `~` into the home directory before the program sees it, so that what is
    compared is the command line hyperfine then times. The two sides must exit alike and
    write the same stdout and the same stderr. One difference is allowed, in both
    streams, because both are text: line endings (the Python's text streams write CR LF
    on Windows, the binary LF; the owner's decision, 2026-12-08), and the compare file
    says when that is the only difference. A case whose sides differ in anything else is
    not timed, and the run fails: two sides that differ are not one workload. A hyperfine
    that fails or cannot be started fails the run too. scripts/ws-bench-report.py reads
    the results. (The count of mise starts that the Linux script takes is not taken here.)

    Nothing it starts may take itself to be at a terminal. On 2026-12-09 a timed Python
    palette did: hyperfine gave it the null device, which Python's isatty() calls a
    terminal on Windows, and it opened its picker on a live home. So this script does not
    rely on how a program detects a terminal. Every program it starts, for the comparison
    and for the timing alike:
      - has WS_NONINTERACTIVE=1 in its own environment (never in the caller's), which ws
        and its Python both obey whatever their output is;
      - has its input closed and its output on a pipe, never a console or the null device
        (hyperfine --input null --output pipe; a hyperfine without those is refused);
      - is waited for no longer than -Deadline seconds (300 by default, for one start by
        this script: a whole hyperfine run of a case is one start, so raise it for a slow
        case), its output included: a program that has ended while something it started
        still holds its output open has not finished. One that has not finished is written
        down with the processes under it and what it had written (<name>.timeout), those
        processes are stopped (that tree, by process id, never by name), and the run fails.
    That holds for the starts that only ask a version or a path as well. Time only
    commands that end by themselves; a picker never does.
#>
[CmdletBinding()]
param(
    [Parameter(Mandatory)][ValidatePattern('^[A-Za-z0-9._-]+$')][string]$Label,
    [Parameter(Mandatory)][string]$Out,
    [string]$Ws = (Join-Path $env:LOCALAPPDATA 'workstation\bin\ws.exe'),
    [string]$PythonWs = '',
    [ValidateRange(2, 1000)][int]$Runs = 30,
    [ValidateRange(0, 100)][int]$Warmup = 5,
    [ValidateRange(1, 86400)][int]$Deadline = 300,
    [Parameter(Mandatory)][string[]]$Case
)
$ErrorActionPreference = 'Stop'

foreach ($c in $Case) {
    if ($c -notmatch '^[A-Za-z0-9._-]+\|[A-Za-z0-9 ._~/=:+,-]*$') { throw "not a case ('name|ws arguments', the arguments plain words): $c" }
}
# hyperfine splits the command line it is given as a shell would: inside double quotes a
# doubled backslash becomes one, and a quote ends the word. A path with either would be
# timed as another path than the one compared, so it is refused (use a drive letter).
function Assert-PlainPath([string]$path) {
    if ($path -and ($path.Contains('\\') -or $path.Contains('"') -or $path.Contains('`') -or $path.Contains('$'))) {
        throw "a path with \\, a quote, a backtick or `$ cannot be handed to hyperfine unchanged: $path"
    }
}
Assert-PlainPath $Ws
Assert-PlainPath $PythonWs
if (-not (Test-Path -LiteralPath $Ws -PathType Leaf)) { throw "no ws binary at $Ws (-Ws names one)" }
if ($PythonWs -and -not (Test-Path -LiteralPath $PythonWs -PathType Leaf)) { throw "no ws.py at $PythonWs" }
$hf = if ($env:WS_BENCH_HYPERFINE) { $env:WS_BENCH_HYPERFINE } else { Get-Command hyperfine -ErrorAction SilentlyContinue | Select-Object -First 1 -ExpandProperty Source }
if (-not $hf) { throw 'hyperfine is not on PATH' }
if (-not (Get-Command $hf -CommandType Application -ErrorAction SilentlyContinue)) { throw "hyperfine cannot be started: $hf" }
New-Item -ItemType Directory -Force -Path $Out | Out-Null

# One process and everything started under it, found by parent, the oldest first: on
# Windows a child keeps its parent's id after the parent has ended, so what a program left
# behind is still found. A process is taken for a child only when it was created no earlier
# than the one whose id it names as its parent: an id is given to another process once its
# owner has ended, and a process older than its "parent" is somebody else's.
function Get-ProcessTree([int]$Id, [datetime]$Since) {
    $found = [System.Collections.Generic.List[object]]::new()
    if ($env:OS -eq 'Windows_NT') {
        $all = @(Get-CimInstance Win32_Process -ErrorAction SilentlyContinue)
        $todo = [System.Collections.Generic.Queue[object]]::new()
        $todo.Enqueue([pscustomobject]@{ Id = $Id; Born = $Since })
        $seen = [System.Collections.Generic.HashSet[int]]::new()
        while ($todo.Count) {
            $one = $todo.Dequeue()
            if (-not $seen.Add($one.Id)) { continue }
            $self = $all | Where-Object { $_.ProcessId -eq $one.Id } | Select-Object -First 1
            # The start itself is this script's own (its handle keeps the id from being
            # given away); anything else must be no older than the parent it was found by.
            $born = $one.Born
            if ($self) {
                if ($one.Id -ne $Id -and $self.CreationDate -lt $one.Born) { continue }
                if ($one.Id -ne $Id) { $born = $self.CreationDate }
                $found.Add([pscustomobject]@{ Id = [int]$self.ProcessId; Text = "pid=$($self.ProcessId) parent=$($self.ParentProcessId) $($self.Name): $($self.CommandLine)" })
            }
            foreach ($p in $all | Where-Object { $_.ParentProcessId -eq $one.Id -and $_.ProcessId -ne $one.Id -and $_.CreationDate -ge $born }) {
                $todo.Enqueue([pscustomobject]@{ Id = [int]$p.ProcessId; Born = $born })
            }
        }
        return $found
    }
    # Elsewhere (the tests' own runs on Linux; this script is Windows's): by parent, from
    # ps. What an ended program left behind has another parent there and is not found.
    $rows = @(& ps -e -o pid=,ppid=,args= 2>$null | ForEach-Object { if ($_ -match '^\s*(\d+)\s+(\d+)\s+(.*)$') { [pscustomobject]@{ Id = [int]$Matches[1]; Parent = [int]$Matches[2]; Text = $_.Trim() } } })
    $todo = [System.Collections.Generic.Queue[int]]::new(); $todo.Enqueue($Id)
    while ($todo.Count) {
        $one = $todo.Dequeue()
        foreach ($r in $rows | Where-Object { $_.Id -eq $one }) { $found.Add($r) }
        foreach ($r in $rows | Where-Object { $_.Parent -eq $one -and $_.Id -ne $one }) { $todo.Enqueue($r.Id) }
    }
    return $found
}

# Start a program as this script starts every one: with exactly these arguments, told it
# has nobody to ask (WS_NONINTERACTIVE=1, in its environment only), its input closed and
# its output on pipes, and given no longer than the deadline to end and to finish writing.
# Past it, the process and everything under it is written down, with what it had written,
# and stopped: those processes, by their ids, and nothing else.
function Start-Supervised {
    param([string]$Program, [string[]]$Arguments, [string]$Name)
    $start = [System.Diagnostics.ProcessStartInfo]::new($Program)
    foreach ($a in $Arguments) { $start.ArgumentList.Add($a) }
    $start.UseShellExecute = $false
    $start.CreateNoWindow = $true
    $start.RedirectStandardInput = $true
    $start.RedirectStandardOutput = $true
    $start.RedirectStandardError = $true
    $start.StandardOutputEncoding = [System.Text.UTF8Encoding]::new($false)
    $start.StandardErrorEncoding = [System.Text.UTF8Encoding]::new($false)
    $start.Environment['WS_NONINTERACTIVE'] = '1'
    $began = Get-Date
    $clock = [System.Diagnostics.Stopwatch]::StartNew()
    $process = [System.Diagnostics.Process]::Start($start)
    try {
        $process.StandardInput.Close()
        # (Not $out and $err: PowerShell's names ignore case, and $Out is the directory.)
        $readErr = $process.StandardError.ReadToEndAsync()
        $readOut = $process.StandardOutput.ReadToEndAsync()
        $ended = $process.WaitForExit($Deadline * 1000)
        # Its output is part of it: something it started may hold the pipe after it ends.
        $left = [Math]::Max(0, $Deadline * 1000 - [int]$clock.ElapsedMilliseconds)
        # (A read that failed is a program that did not finish writing, not an error of ours.)
        $wrote = $false
        try { $wrote = $ended -and [System.Threading.Tasks.Task]::WaitAll([System.Threading.Tasks.Task[]]@($readOut, $readErr), $left) } catch { $wrote = $false }
        if ($ended -and $wrote) {
            return [pscustomobject]@{ Out = $readOut.Result; Err = $readErr.Result; Exit = $process.ExitCode; TimedOut = $false }
        }
        $tree = @()
        try {
            $tree = @(Get-ProcessTree $process.Id $began)
            $why = if ($ended) { 'ended, but something it started still holds its output' } else { 'not finished' }
            Set-Content -LiteralPath (Join-Path $Out "$Name.timeout") -Value (@("$why after $Deadline s: $Program $($Arguments -join ' ')") + @($tree | ForEach-Object Text))
        } catch {
            [Console]::Error.WriteLine("ws-bench: could not write down what $Name had running ($($_.Exception.Message))")
        } finally {
            # Whatever happened to the record: stop them. The program and its tree, then
            # any of them found by parent that the first did not reach.
            try { if (-not $process.HasExited) { $process.Kill($true) } } catch { [Console]::Error.WriteLine("ws-bench: could not stop $Name ($($_.Exception.Message))") }
            foreach ($p in $tree | Where-Object { $_.Id -ne $PID }) {
                try { Stop-Process -Id $p.Id -Force -ErrorAction Stop } catch { $null = $_ }   # already gone
            }
            $null = $process.WaitForExit(10000)
        }
        # What it had written, now that nothing holds the pipes.
        $had = ''
        try { if ([System.Threading.Tasks.Task]::WaitAll([System.Threading.Tasks.Task[]]@($readOut, $readErr), 5000)) { $had = "$($readOut.Result)$($readErr.Result)" } } catch { $had = '' }
        if ($had) { try { Add-Content -LiteralPath (Join-Path $Out "$Name.timeout") -Value @('-- what it had written:', $had) } catch { $null = $_ } }
        [Console]::Error.WriteLine("ws-bench: $Name did not finish within $Deadline s and was stopped (see $(Join-Path $Out "$Name.timeout"))")
        return [pscustomobject]@{ Out = ''; Err = $had; Exit = $null; TimedOut = $true }
    } finally { $process.Dispose() }
}

$script:failed = $false
Get-ChildItem -LiteralPath $Out -Filter "$Label@*.timeout" -ErrorAction SilentlyContinue | Remove-Item -Force

# A hyperfine that cannot close a program's input and read its output from a pipe would
# give it the null device or the console: nothing is timed with one.
$asked = Start-Supervised $hf @('--help') "$Label@hyperfine-help"
if ($asked.TimedOut) { throw 'hyperfine did not answer --help: nothing is timed' }
$hfHelp = $asked.Out
if ($hfHelp -notmatch '(?s)--output.*pipe') { throw "this hyperfine cannot send a program's output to a pipe (--output pipe): nothing is timed" }
if ($hfHelp -notmatch '--input') { throw "this hyperfine cannot close a program's input (--input null): nothing is timed" }

$mise = Get-Command mise.exe -ErrorAction SilentlyContinue | Select-Object -First 1 -ExpandProperty Source
$py = ''
if ($PythonWs) {
    $py = if ($env:WS_BENCH_PYTHON) { $env:WS_BENCH_PYTHON }
    elseif ($mise) { (Start-Supervised $mise @('-C', $env:USERPROFILE, 'which', 'python') "$Label@which-python").Out.Trim() }
    else { Get-Command python.exe -ErrorAction SilentlyContinue | Select-Object -First 1 -ExpandProperty Source }
    if (-not $py) { throw '-PythonWs given, but no Python was found (WS_BENCH_PYTHON names one)' }
    Assert-PlainPath $py
}

function Get-FirstLine([string]$Program, [string[]]$Arguments) {
    $ran = Start-Supervised $Program $Arguments "$Label@host-$([System.IO.Path]::GetFileNameWithoutExtension($Program))"
    if ($ran.TimedOut) { $script:failed = $true; return "(did not answer within $Deadline s)" }
    (("$($ran.Out)$($ran.Err)" -split "`r?`n") | Where-Object { $_ } | Select-Object -First 1)
}
$hostLines = @(
    "label: $Label"
    "ws: $(Get-FirstLine $Ws @('--version'))"
    if ($mise) { "mise: $(Get-FirstLine $mise @('--version'))" }
    if ($py) { "python: $(Get-FirstLine $py @('--version'))" }
    "hyperfine: $(Get-FirstLine $hf @('--version'))"
    "pwsh: $($PSVersionTable.PSVersion)  cpus: $([Environment]::ProcessorCount)"
    "runs: $Runs  warmup: $Warmup  deadline: $Deadline s"
)
Set-Content -LiteralPath (Join-Path $Out "$Label@host.txt") -Value $hostLines

function Measure-One {
    param([string]$Name, [string]$CommandLine)
    $arguments = @('-N', '--warmup', "$Warmup", '--runs', "$Runs", '--ignore-failure', '--input', 'null', '--output', 'pipe',
        '--export-json', (Join-Path $Out "$Name.json"), '--command-name', $Name, $CommandLine)
    try {
        $ran = Start-Supervised $hf $arguments $Name
        Set-Content -LiteralPath (Join-Path $Out "$Name.err") -Value "$($ran.Out)$($ran.Err)"
        $code = if ($ran.TimedOut) { "not finished within $Deadline s" } else { $ran.Exit }
    } catch { $code = "not started: $($_.Exception.Message)" }
    if ($code -ne 0) {
        [Console]::Error.WriteLine("ws-bench: hyperfine failed for $Name ($code; see $(Join-Path $Out "$Name.err"))")
        $script:failed = $true
    }
}

Measure-One "$Label@part@ws-starts" "`"$Ws`" --version"
if ($mise) {
    Measure-One "$Label@part@mise-starts" "`"$mise`" --version"
    Measure-One "$Label@part@mise-finds-python" "`"$mise`" -C `"$env:USERPROFILE`" which python"
    Measure-One "$Label@part@mise-dot-status" "`"$mise`" -C `"$env:USERPROFILE`" dot status --json"
}
if ($py) { Measure-One "$Label@part@python-starts" "`"$py`" -c pass" }

$compare = Join-Path $Out "$Label@compare.txt"
Set-Content -LiteralPath $compare -Value @()
$different = $false
foreach ($c in $Case) {
    $name, $arguments = $c -split '\|', 2
    $words = @($arguments -split ' ' | Where-Object { $_ -ne '' })
    $wsRun = Start-Supervised $Ws $words "$Label@$name@ws.compare"
    if ($wsRun.TimedOut) {
        Add-Content -LiteralPath $compare -Value "${name}: ws did not finish within $Deadline s (not timed)"
        $script:failed = $true
        continue
    }
    $line = "${name}: ws exit=$($wsRun.Exit) chars=$($wsRun.Out.Length)"
    if ($py) {
        $pyRun = Start-Supervised $py (@($PythonWs) + $words) "$Label@$name@python.compare"
        if ($pyRun.TimedOut) {
            Add-Content -LiteralPath $compare -Value "$line; python did not finish within $Deadline s (not timed)"
            $script:failed = $true
            continue
        }
        $exact = $wsRun.Out -ceq $pyRun.Out -and $wsRun.Err -ceq $pyRun.Err
        $text = ($wsRun.Out -replace "`r`n", "`n") -ceq ($pyRun.Out -replace "`r`n", "`n") -and
            ($wsRun.Err -replace "`r`n", "`n") -ceq ($pyRun.Err -replace "`r`n", "`n")
        $same = if ($wsRun.Exit -ne $pyRun.Exit -or -not $text) { $different = $true; 'DIFFERENT' }
        elseif ($exact) { 'same' }
        else { 'same (line endings differ)' }
        $line += "; python exit=$($pyRun.Exit) chars=$($pyRun.Out.Length); output, stderr and status: $same"
        if ($same -eq 'DIFFERENT') {
            if ($wsRun.Exit -ne $pyRun.Exit) { $line += ' [exit status]' }
            if (($wsRun.Out -replace "`r`n", "`n") -cne ($pyRun.Out -replace "`r`n", "`n")) { $line += ' [stdout]' }
            if (($wsRun.Err -replace "`r`n", "`n") -cne ($pyRun.Err -replace "`r`n", "`n")) { $line += ' [stderr]' }
            Add-Content -LiteralPath $compare -Value "$line (not timed)"
            continue
        }
    }
    Add-Content -LiteralPath $compare -Value $line
    Measure-One "$Label@$name@ws" "`"$Ws`" $arguments"
    if ($py) { Measure-One "$Label@$name@python" "`"$py`" `"$PythonWs`" $arguments" }
}
if ($different) {
    [Console]::Error.WriteLine("ws-bench: a case's two sides differ (see $compare): it was not timed")
    exit 1
}
if ($script:failed) { exit 1 }
Write-Output "ws-bench: $Label written to $Out"
