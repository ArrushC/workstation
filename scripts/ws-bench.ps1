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
    commands and a copy of the state (WS_STATE_DIR) on a real host. Before timing it checks
    that the two sides of a case exit alike and print the same text; a case whose sides
    differ is not timed, and the run fails: two sides that differ are not one workload. scripts/ws-bench-report.py reads the
    results. (The count of mise starts that the Linux script takes is not taken here.)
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
if (-not (Test-Path -LiteralPath $Ws -PathType Leaf)) { throw "no ws binary at $Ws (-Ws names one)" }
if ($PythonWs -and -not (Test-Path -LiteralPath $PythonWs -PathType Leaf)) { throw "no ws.py at $PythonWs" }
$hf = if ($env:WS_BENCH_HYPERFINE) { $env:WS_BENCH_HYPERFINE } else { (Get-Command hyperfine -ErrorAction SilentlyContinue).Source }
if (-not $hf) { throw 'hyperfine is not on PATH' }
$mise = (Get-Command mise.exe -ErrorAction SilentlyContinue).Source
$py = ''
if ($PythonWs) {
    $py = if ($env:WS_BENCH_PYTHON) { $env:WS_BENCH_PYTHON } elseif ($mise) { (& $mise -C $env:USERPROFILE which python).Trim() } else { (Get-Command python.exe).Source }
    if (-not $py) { throw '-PythonWs given, but no Python was found (WS_BENCH_PYTHON names one)' }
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

function Measure-One {
    param([string]$Name, [string]$CommandLine)
    & $hf -N --warmup $Warmup --runs $Runs --ignore-failure --export-json (Join-Path $Out "$Name.json") `
        --command-name $Name $CommandLine *> (Join-Path $Out "$Name.err")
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
    $wsText = (& $Ws @words 2>$null | Out-String)
    $wsCode = $LASTEXITCODE
    $line = "${name}: ws exit=$wsCode chars=$($wsText.Length)"
    if ($py) {
        $pyText = (& $py $PythonWs @words 2>$null | Out-String)
        $pyCode = $LASTEXITCODE
        $same = if ($wsCode -eq $pyCode -and $wsText -ceq $pyText) { 'same' } else { $different = $true; 'DIFFERENT' }
        $line += "; python exit=$pyCode chars=$($pyText.Length); output and status: $same"
        if ($same -eq 'DIFFERENT') {
            Add-Content -LiteralPath $compare -Value "$line (not timed)"
            continue
        }
    }
    Add-Content -LiteralPath $compare -Value $line
    Measure-One "$Label@$name@ws" "`"$Ws`" $arguments"
    if ($py) { Measure-One "$Label@$name@python" "`"$py`" `"$PythonWs`" $arguments" }
}
if ($different) {
    Write-Error "a case's two sides differ (see $compare): it was not timed"
    exit 1
}
Write-Output "ws-bench: $Label written to $Out"
