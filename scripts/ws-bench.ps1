#Requires -Version 7.0
<#
.SYNOPSIS
    Time ws commands on Windows the way scripts/ws-bench.sh does on Linux.
.DESCRIPTION
    ws-bench.ps1 -Label <name> -Out <dir> [-Ws <ws.exe>] [-PythonWs <ws.py>] [-Runs N]
                 [-Warmup N] -Case 'case-name|ws arguments', ...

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
#>
[CmdletBinding()]
param(
    [Parameter(Mandatory)][ValidatePattern('^[A-Za-z0-9._-]+$')][string]$Label,
    [Parameter(Mandatory)][string]$Out,
    [string]$Ws = (Join-Path $env:LOCALAPPDATA 'workstation\bin\ws.exe'),
    [string]$PythonWs = '',
    [ValidateRange(2, 1000)][int]$Runs = 30,
    [ValidateRange(0, 100)][int]$Warmup = 5,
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
$hf = if ($env:WS_BENCH_HYPERFINE) { $env:WS_BENCH_HYPERFINE } else { (Get-Command hyperfine -ErrorAction SilentlyContinue).Source }
if (-not $hf) { throw 'hyperfine is not on PATH' }
if (-not (Get-Command $hf -CommandType Application -ErrorAction SilentlyContinue)) { throw "hyperfine cannot be started: $hf" }
$mise = (Get-Command mise.exe -ErrorAction SilentlyContinue).Source
$py = ''
if ($PythonWs) {
    $py = if ($env:WS_BENCH_PYTHON) { $env:WS_BENCH_PYTHON } elseif ($mise) { (& $mise -C $env:USERPROFILE which python).Trim() } else { (Get-Command python.exe).Source }
    if (-not $py) { throw '-PythonWs given, but no Python was found (WS_BENCH_PYTHON names one)' }
    Assert-PlainPath $py
}
New-Item -ItemType Directory -Force -Path $Out | Out-Null

$hostLines = @(
    "label: $Label"
    "ws: $(& $Ws --version | Select-Object -First 1)"
    if ($mise) { "mise: $(& $mise --version | Select-Object -First 1)" }
    if ($py) { "python: $(& $py --version)" }
    "hyperfine: $(& $hf --version | Select-Object -First 1)"
    "pwsh: $($PSVersionTable.PSVersion)  cpus: $([Environment]::ProcessorCount)"
    "runs: $Runs  warmup: $Warmup"
)
Set-Content -LiteralPath (Join-Path $Out "$Label@host.txt") -Value $hostLines

$script:failed = $false
function Measure-One {
    param([string]$Name, [string]$CommandLine)
    $global:LASTEXITCODE = 0
    try {
        & $hf -N --warmup $Warmup --runs $Runs --ignore-failure --export-json (Join-Path $Out "$Name.json") `
            --command-name $Name $CommandLine *> (Join-Path $Out "$Name.err")
        $code = $LASTEXITCODE
    } catch { $code = "not started: $($_.Exception.Message)" }
    if ($code -ne 0) {
        [Console]::Error.WriteLine("ws-bench: hyperfine failed for $Name ($code; see $(Join-Path $Out "$Name.err"))")
        $script:failed = $true
    }
}

# Start a program with exactly these arguments, nothing between: stdout, stderr (as
# UTF-8 text, bytes otherwise untouched) and the exit status.
function Invoke-Plain {
    param([string]$Program, [string[]]$Arguments)
    $start = [System.Diagnostics.ProcessStartInfo]::new($Program)
    foreach ($a in $Arguments) { $start.ArgumentList.Add($a) }
    $start.UseShellExecute = $false
    $start.CreateNoWindow = $true
    $start.RedirectStandardInput = $true
    $start.RedirectStandardOutput = $true
    $start.RedirectStandardError = $true
    $start.StandardOutputEncoding = [System.Text.UTF8Encoding]::new($false)
    $start.StandardErrorEncoding = [System.Text.UTF8Encoding]::new($false)
    $process = [System.Diagnostics.Process]::Start($start)
    try {
        $process.StandardInput.Close()
        $err = $process.StandardError.ReadToEndAsync()
        $out = $process.StandardOutput.ReadToEnd()
        $process.WaitForExit()
        [pscustomobject]@{ Out = $out; Err = $err.Result; Exit = $process.ExitCode }
    } finally { $process.Dispose() }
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
    $wsRun = Invoke-Plain $Ws $words
    $line = "${name}: ws exit=$($wsRun.Exit) chars=$($wsRun.Out.Length)"
    if ($py) {
        $pyRun = Invoke-Plain $py (@($PythonWs) + $words)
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
