#Requires -Version 7.0
<#
.SYNOPSIS
    Time ws commands on Windows the way scripts/ws-bench.sh does on Linux.
.DESCRIPTION
    ws-bench.ps1 -Label <name> -Out <dir> [-Ws <ws.exe>] [-PythonWs <ws.py>] [-Runs N]
                 [-Warmup N] [-Deadline SECONDS] [-StandIns DIR] -Case 'case-name|ws arguments', ...

    For each case, with hyperfine and no shell in between:
      <label>@<case>@ws       the binary, as the profile's ws function starts it
      <label>@<case>@python   the Python started directly (only with -PythonWs, and only
                              meaningful for a command the Python still has: none from
                              stage 2.6c, when ws.py hands every command to the binary)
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
        down with the processes found under it and what it had written (<name>.timeout),
        those processes are stopped, and THE WHOLE RUN ENDS THERE, exit 1: nothing more is
        started, whether or not the record could be written.
    That holds for the starts that only ask a version or a path as well. Time only
    commands that end by themselves; a picker never does.

    A workspace command (open, resume) looks for what holds workspaces and asks it,
    zoxide and mise things. A case of one is timed only among stand-ins: -StandIns names
    their directory, and hc, zellij, zoxide, mise and fzf must each be found there or
    nowhere, on the PATH the cases would run with. Checked before anything is started.
    A case of backup, services or debug (stage 2.6a) starts restic, process-compose or rr
    through mise or directly. It is timed only among stand-ins (mise, restic,
    process-compose and rr each found there or nowhere), with a scratch state and
    configuration directory (WS_STATE_DIR, WS_CONFIG_DIR set, to directories that are
    there), and with no setting of restic, process-compose, rr or pueue in the environment
    (RESTIC_*, PC_*, RR_*, _RR_*, PUEUE_*). A case of backup config opens an editor and is
    never timed.
    A case of runs start, runs rerun or bench run starts a workload and writes a record:
    it is held to the same rule, and also to a scratch state directory (WS_STATE_DIR set,
    to a directory that is there). Time only a harmless command that ends by itself: the
    workload must be bounded by itself. The scratch-state and stand-in checks are
    safeguards, not a sandbox.

    How processes are stopped, and what is not claimed. The program itself is stopped
    through the handle it was started with. Anything found under it (by parent id, never
    by name) is opened first and stopped only through that handle, and only if the process
    behind the handle was created when the one that was found was: an id that has passed to
    another process is left alone. Stopping is then checked: "stopped" is said only when
    every one of them has ended; one that could not be opened, checked or ended is named
    and the run says so. Not reached, and not claimed: a process whose parent was itself
    started by the program and has already ended is not found by parent id, so it is not
    seen and not stopped; and a program that ends, closes its output and leaves something
    running is taken to have finished. Run anything that could open a picker only in a
    scratch environment (home, checkout, pointer, state, configuration, working and
    temporary directories, tools' data), never against a live home: these are safeguards,
    not a licence.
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
    [string]$StandIns = '',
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
foreach ($c in $Case) {
    $words = @((($c -split '\|', 2)[1] -split ' ') | Where-Object { $_ -ne '' })
    $first = $words | Select-Object -First 1
    $second = $words | Select-Object -Skip 1 -First 1
    $caseName = ($c -split '\|', 2)[0]
    $workload = ("$first $second") -in 'runs start', 'runs rerun', 'bench run'
    if ($workload -and (-not $env:WS_STATE_DIR -or -not (Test-Path -LiteralPath $env:WS_STATE_DIR -PathType Container))) {
        throw "case $caseName starts a workload and writes a record: it is timed only with a scratch state directory (WS_STATE_DIR) and among stand-ins (-StandIns <their directory>)"
    }
    if ("$first $second" -eq 'backup config') { throw "case $caseName opens an editor: it is never timed" }
    if ($first -in 'backup', 'services', 'debug') {
        $scratch = { param($dir) $dir -and (Test-Path -LiteralPath $dir -PathType Container) }
        if (-not (& $scratch $env:WS_STATE_DIR) -or -not (& $scratch $env:WS_CONFIG_DIR)) {
            throw "case $caseName starts restic, process-compose or rr: it is timed only with a scratch state and configuration directory (WS_STATE_DIR, WS_CONFIG_DIR) and among stand-ins (-StandIns <their directory>)"
        }
        foreach ($name in (Get-ChildItem env: | ForEach-Object Name)) {
            $upper = $name.ToUpperInvariant()
            if ($upper.StartsWith('RESTIC_') -or $upper.StartsWith('PC_') -or $upper.StartsWith('RR_') -or $upper.StartsWith('_RR_') -or $upper.StartsWith('PUEUE_')) {
                throw "case $caseName starts restic, process-compose or rr, and $name is set: no setting of theirs may reach a measurement"
            }
        }
        if (-not $StandIns -or -not (Test-Path -LiteralPath $StandIns -PathType Container)) {
            throw "case $caseName starts restic, process-compose or rr: it is timed only among stand-ins (-StandIns <their directory>)"
        }
        $among = (Resolve-Path -LiteralPath $StandIns).ProviderPath.TrimEnd('\', '/')
        $extensions = @('') + @(($env:PATHEXT -split ';') | Where-Object { $_ }) + @('.exe') | Select-Object -Unique
        foreach ($dir in ($env:PATH -split [IO.Path]::PathSeparator | Where-Object { $_ })) {
            $where = try { (Resolve-Path -LiteralPath $dir -ErrorAction Stop).ProviderPath.TrimEnd('\', '/') } catch { continue }
            if ($where -eq $among) { continue }
            foreach ($tool in 'mise', 'restic', 'process-compose', 'rr') {
                foreach ($extension in $extensions) {
                    $found = Join-Path $where "$tool$extension"
                    if (Test-Path -LiteralPath $found -PathType Leaf) {
                        throw "case $caseName starts restic, process-compose or rr, and $tool on PATH is $found, not a stand-in in ${among}: nothing is timed"
                    }
                }
            }
        }
        continue
    }
    if ($first -notin 'open', 'resume' -and -not $workload) { continue }
    if (-not $StandIns -or -not (Test-Path -LiteralPath $StandIns -PathType Container)) {
        throw "case $caseName is a workspace command: it is timed only among stand-ins (-StandIns <their directory>)"
    }
    $among = (Resolve-Path -LiteralPath $StandIns).ProviderPath.TrimEnd('\', '/')
    # Every directory on PATH, and the name with every extension a program can have: ws
    # looks for <tool> and <tool>.exe, its Python by PATHEXT, and nothing of the machine's
    # may be reachable behind a stand-in either.
    $extensions = @('') + @(($env:PATHEXT -split ';') | Where-Object { $_ }) + @('.exe') | Select-Object -Unique
    foreach ($dir in ($env:PATH -split [IO.Path]::PathSeparator | Where-Object { $_ })) {
        $where = try { (Resolve-Path -LiteralPath $dir -ErrorAction Stop).ProviderPath.TrimEnd('\', '/') } catch { continue }
        if ($where -eq $among) { continue }
        foreach ($tool in 'hc', 'zellij', 'zoxide', 'mise', 'fzf') {
            foreach ($extension in $extensions) {
                $found = Join-Path $where "$tool$extension"
                if (Test-Path -LiteralPath $found -PathType Leaf) {
                    throw "case $caseName is a workspace command, and $tool on PATH is $found, not a stand-in in ${among}: nothing is timed"
                }
            }
        }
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
                $found.Add([pscustomobject]@{ Id = [int]$self.ProcessId; Born = [datetime]$self.CreationDate; Text = "pid=$($self.ProcessId) parent=$($self.ParentProcessId) $($self.Name): $($self.CommandLine)" })
            }
            foreach ($p in $all | Where-Object { $_.ParentProcessId -eq $one.Id -and $_.ProcessId -ne $one.Id -and $_.CreationDate -ge $born }) {
                $todo.Enqueue([pscustomobject]@{ Id = [int]$p.ProcessId; Born = $born })
            }
        }
        return $found
    }
    # Elsewhere (the tests' own runs on Linux; this script is Windows's): by parent, from
    # ps. What an ended program left behind has another parent there and is not found.
    $rows = @(& ps -e -o pid=,ppid=,args= 2>$null | ForEach-Object { if ($_ -match '^\s*(\d+)\s+(\d+)\s+(.*)$') { [pscustomobject]@{ Id = [int]$Matches[1]; Parent = [int]$Matches[2]; Born = $null; Text = $_.Trim() } } })
    $todo = [System.Collections.Generic.Queue[int]]::new(); $todo.Enqueue($Id)
    while ($todo.Count) {
        $one = $todo.Dequeue()
        foreach ($r in $rows | Where-Object { $_.Id -eq $one }) {
            try { $seenNow = [System.Diagnostics.Process]::GetProcessById($r.Id); $r.Born = $seenNow.StartTime; $seenNow.Dispose() } catch { continue }   # gone already
            $found.Add($r)
        }
        foreach ($r in $rows | Where-Object { $_.Parent -eq $one -and $_.Id -ne $one }) { $todo.Enqueue($r.Id) }
    }
    return $found
}

# Stop a start and what was found under it, and say what could not be accounted for (an
# empty answer: every one of them has ended). The start is stopped through the handle it
# was started with. Each other one is opened, and stopped through that handle only if the
# process behind it was created when the found one was (within 50 ms: the two clocks are
# the same clock read two ways): a handle keeps its id from passing on, so what is stopped
# is what was checked. An id nothing has any more has ended; an id another process has now
# means the found one has ended, and that other process is not touched.
function Stop-Found {
    param([System.Diagnostics.Process]$Root, [object[]]$Tree, [int]$WaitMs = 10000)
    $unaccounted = [System.Collections.Generic.List[string]]::new()
    $held = [System.Collections.Generic.List[object]]::new()
    foreach ($p in $Tree | Where-Object { $_.Id -ne $PID -and $_.Id -ne $Root.Id }) {
        $handle = $null
        try { $handle = [System.Diagnostics.Process]::GetProcessById($p.Id) }
        catch [System.ArgumentException] { continue }   # no such process: it has ended
        catch { $unaccounted.Add("$($p.Text) (could not be opened: $($_.Exception.Message))"); continue }
        # The handle itself, now: everything below goes through it, and while it is held
        # the id cannot pass to another process.
        try { $null = $handle.SafeHandle }
        catch {
            $why = $_.Exception.Message
            $handle.Dispose()
            try { [System.Diagnostics.Process]::GetProcessById($p.Id).Dispose() } catch [System.ArgumentException] { continue } catch { $null = $_ }   # ended meanwhile
            $unaccounted.Add("$($p.Text) (no handle to it could be had: $why; not signalled)"); continue
        }
        $same = $null
        try { if ($null -ne $p.Born) { $same = [Math]::Abs(($handle.StartTime - $p.Born).TotalMilliseconds) -le 50 } } catch { $same = $null }
        if ($null -eq $same) {
            $gone = $false
            try { $gone = $handle.HasExited } catch { $gone = $false }
            if (-not $gone) { $unaccounted.Add("$($p.Text) (it could not be checked to be the process that was found; not signalled)") }
            $handle.Dispose(); continue
        }
        if (-not $same) { $handle.Dispose(); continue }   # another process has the id now
        $held.Add([pscustomobject]@{ Handle = $handle; Text = $p.Text })
    }
    # (Kill(), not Kill($true): that would stop descendants by .NET's own walk, unchecked by this one.)
    try { if (-not $Root.HasExited) { $Root.Kill() } } catch { $null = $_ }   # judged below by whether it ended
    foreach ($h in $held) { try { $h.Handle.Kill() } catch { $null = $_ } }
    $clock = [System.Diagnostics.Stopwatch]::StartNew()
    foreach ($h in @([pscustomobject]@{ Handle = $Root; Text = "pid=$($Root.Id) (the start itself)" }) + @($held)) {
        $ended = $false
        try { $ended = $h.Handle.WaitForExit([Math]::Max(0, $WaitMs - [int]$clock.ElapsedMilliseconds)) } catch { $ended = $false }
        if (-not $ended) { $unaccounted.Add("$($h.Text) (still running after being stopped)") }
    }
    foreach ($h in $held) { $h.Handle.Dispose() }
    return , $unaccounted
}

# Start a program as this script starts every one: with exactly these arguments, told it
# has nobody to ask (WS_NONINTERACTIVE=1, in its environment only), its input closed and
# its output on pipes, and given no longer than the deadline to end and to finish writing.
# Past it the run is over: the process and what is found under it are written down (where
# that can be done) with what it had written, they are stopped, and the script exits 1.
# That it is overdue is known from the clock; nothing depends on the record.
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
            return [pscustomobject]@{ Out = $readOut.Result; Err = $readErr.Result; Exit = $process.ExitCode }
        }
        # From here the run is over, whatever goes wrong below (see Measure-One's catch).
        $script:overdue = $true
        $why = if ($ended) { 'ended, but something it started still holds its output' } else { 'not finished' }
        $record = @("$why after $Deadline s: $Program $($Arguments -join ' ')")
        $unstopped = [System.Collections.Generic.List[string]]::new()
        try {
            $tree = @()
            try { $tree = @(Get-ProcessTree $process.Id $began) } catch { $unstopped.Add("(the processes under it could not be listed: $($_.Exception.Message))") }
            $record += @($tree | ForEach-Object Text)
            # Twice: what was started between the list and the stop is found the second time.
            foreach ($round in 1, 2) {
                $failedToStop = Stop-Found $process $tree
                $tree = @()
                try { $tree = @(Get-ProcessTree $process.Id $began | Where-Object { $_.Id -ne $process.Id }) } catch { $null = $_ }
                if ($round -eq 2 -or $tree.Count -eq 0) { foreach ($f in $failedToStop) { $unstopped.Add($f) } }
                if ($tree.Count -eq 0) { break }
                if ($round -eq 2) { foreach ($t in $tree) { $unstopped.Add("$($t.Text) (found under it after the stop)") } }
            }
        } catch {
            $unstopped.Add("(stopping it failed: $($_.Exception.Message))")
            try { if (-not $process.HasExited) { $process.Kill() } } catch { $null = $_ }
        }
        # What it had written, now that nothing should hold the pipes.
        try { if ([System.Threading.Tasks.Task]::WaitAll([System.Threading.Tasks.Task[]]@($readOut, $readErr), 5000)) { $had = "$($readOut.Result)$($readErr.Result)"; if ($had) { $record += @('-- what it had written:', $had) } } } catch { $null = $_ }
        if ($unstopped.Count) { $record += @('-- NOT ACCOUNTED FOR after the stop:') + @($unstopped) }
        $file = Join-Path $Out "$Name.timeout"
        $kept = $false
        try { Set-Content -LiteralPath $file -Value $record -ErrorAction Stop; $kept = $true } catch { $kept = $false }
        if ($kept) { [Console]::Error.WriteLine("ws-bench: ${Name}: $why within $Deadline s (see $file)") }
        else {
            [Console]::Error.WriteLine("ws-bench: ${Name}: $why within $Deadline s (the record could not be written; it is:)")
            foreach ($line in $record) { [Console]::Error.WriteLine("  $line") }
        }
        $compareFile = Join-Path $Out "$Label@compare.txt"
        if (Test-Path -LiteralPath $compareFile) { try { Add-Content -LiteralPath $compareFile -Value "$($Name -replace "^$([regex]::Escape($Label))@", ''): $why within $Deadline s; the run ended there" } catch { $null = $_ } }
        if ($unstopped.Count -eq 0) {
            [Console]::Error.WriteLine('ws-bench: it and every process found under it have ended. The run ends here: nothing else is started.')
        } else {
            [Console]::Error.WriteLine('ws-bench: NOT ALL OF IT COULD BE STOPPED OR ACCOUNTED FOR (look for these yourself):')
            foreach ($line in $unstopped) { [Console]::Error.WriteLine("  $line") }
            [Console]::Error.WriteLine('ws-bench: the run ends here: nothing else is started.')
        }
        [Console]::Error.WriteLine('ws-bench: (a process whose parent it started and has ended is not found by this)')
        exit 1
    } finally { $process.Dispose() }
}

$script:overdue = $false
$script:failed = $false   # a hyperfine that failed; a start past its deadline never gets this far
Get-ChildItem -LiteralPath $Out -File -Filter "$Label@*.timeout" -ErrorAction SilentlyContinue | Remove-Item -Force

# A hyperfine that cannot close a program's input and read its output from a pipe would
# give it the null device or the console: nothing is timed with one.
$asked = Start-Supervised $hf @('--help') "$Label@hyperfine-help"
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
        $code = $ran.Exit
    } catch {
        # A start past its deadline ends the run even if reporting it failed.
        if ($script:overdue) { [Console]::Error.WriteLine("ws-bench: $Name was past its deadline, and reporting that failed: $($_.Exception.Message)"); exit 1 }
        $code = "not started: $($_.Exception.Message)"
    }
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
    $line = "${name}: ws exit=$($wsRun.Exit) chars=$($wsRun.Out.Length)"
    if ($py) {
        $pyRun = Start-Supervised $py (@($PythonWs) + $words) "$Label@$name@python.compare"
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
