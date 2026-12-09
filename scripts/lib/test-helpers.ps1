# test-helpers.ps1 -- shared plumbing for scripts/test-*.ps1, which test bootstrap.ps1's
# functions without running the bootstrap. Each test dot-sources it first:
#   . (Join-Path $PSScriptRoot 'lib\test-helpers.ps1')
# It gives them:
#  - Read-ScriptAst / Get-AstFunction / Import-AstFunction: a script's functions, taken
#    from its AST (a parse error or a missing function stops the test)
#  - Write-Log/Ok/Warn/Fail stand-ins: every line goes to $script:events ("log: ...",
#    "ok: ...", "warn: ..."), warnings also to $script:warnings, and Write-Fail throws
#    "WRITE-FAIL: ..." instead of exiting
#  - a `mise` stub that records each call in $script:miseCalls and answers from
#    $script:miseReply (the first key found in the call -> its Out and Exit)
#  - Assert, Test-Case (each case runs on its own, so one failure doesn't hide the
#    rest), New-TestTempDir, New-TestFile, Read-Text, Assert-Stub, Complete-Test
#  - New-ArgvRecorder: a real program that records the arguments it was started with
# A test redefines any of these after the dot-source when it needs its own.
# Windows PowerShell 5.1 and pwsh; ASCII only (5.1 reads a BOM-less file in the ANSI
# code page).

# Parsed with its errors checked: a broken script fails here, not later as a
# missing command.
function Read-ScriptAst {
    param([Parameter(Mandatory)][string]$Path)
    $parseErrors = $null
    $ast = [System.Management.Automation.Language.Parser]::ParseFile($Path, [ref]$null, [ref]$parseErrors)
    if ($parseErrors) { throw "parse errors in ${Path}: $(($parseErrors | ForEach-Object { $_.ToString() }) -join '; ')" }
    return $ast
}

# The named functions' definitions; throws when one is missing.
function Get-AstFunction {
    param([Parameter(Mandatory)]$Ast, [Parameter(Mandatory)][string[]]$Name)
    $found = @($Ast.FindAll({ param($n) $n -is [System.Management.Automation.Language.FunctionDefinitionAst] -and $n.Name -in $Name }, $true))
    $missing = @($Name | Where-Object { $_ -notin @($found | ForEach-Object { $_.Name }) })
    if ($missing.Count -gt 0) { throw "missing function(s): $($missing -join ', ')" }
    return $found
}

# A script block that defines the named functions; dot-source it so they land in the
# caller's scope:  . (Import-AstFunction $ast 'Install-Mise', 'Initialize-MiseEnv')
function Import-AstFunction {
    param([Parameter(Mandatory)]$Ast, [Parameter(Mandatory)][string[]]$Name)
    $text = @(Get-AstFunction -Ast $Ast -Name $Name | ForEach-Object { $_.Extent.Text }) -join "`n`n"
    return [scriptblock]::Create($text)
}

$script:events = New-Object System.Collections.Generic.List[string]
$script:warnings = New-Object System.Collections.Generic.List[string]
function Write-Log { param($m) $script:events.Add("log: $m") }
function Write-Ok { param($m) $script:events.Add("ok: $m") }
function Write-Warn { param($m) $script:events.Add("warn: $m"); $script:warnings.Add([string]$m) }
# Write-Fail exits bootstrap.ps1; here it throws so a case can assert on it.
function Write-Fail { param($m) throw "WRITE-FAIL: $m" }

# Functions win over mise.exe on PATH; Assert-Stub 'mise' checks that one did.
$script:miseCalls = New-Object System.Collections.Generic.List[string]
$script:miseReply = @{}
function mise {
    $line = $args -join ' '
    $script:miseCalls.Add("mise $line")
    $exit = 0
    foreach ($k in $script:miseReply.Keys) {
        if ($line.Contains($k)) {
            $r = $script:miseReply[$k]
            if ($r.ContainsKey('Out')) { $r.Out }
            $exit = $r.Exit
            break
        }
    }
    $global:LASTEXITCODE = $exit
}

# Refuse to run unless each name resolves to a function (a stub), never the real tool.
function Assert-Stub {
    param([Parameter(Mandatory)][string[]]$Name)
    foreach ($c in $Name) {
        if ((Get-Command $c).CommandType -ne 'Function') { throw "refusing to run: $c does not resolve to the test stub" }
    }
}

function Assert([bool]$cond, [string]$msg) { if (-not $cond) { throw "FAIL: $msg" } }

$script:failures = New-Object System.Collections.Generic.List[string]
function Test-Case([string]$Name, [scriptblock]$Body) {
    try {
        $script:warnings.Clear()
        & $Body
        Write-Host "  ok    $Name"
    } catch {
        $script:failures.Add($Name)
        Write-Host "  FAIL  $Name -- $($_.Exception.Message)"
    }
}

function New-TestTempDir([string]$Prefix) {
    $dir = Join-Path ([System.IO.Path]::GetTempPath()) ($Prefix + [guid]::NewGuid())
    New-Item -ItemType Directory -Path $dir | Out-Null
    return $dir
}
function New-TestFile([string]$Path, [string]$Content = 'x') {
    New-Item -ItemType Directory -Force -Path (Split-Path $Path -Parent) | Out-Null
    [System.IO.File]::WriteAllText($Path, $Content)
}
function Read-Text([string]$Path) { [System.IO.File]::ReadAllText($Path) }

# The last line of every test: throw when a case failed. A CI step ends with
# `exit $LASTEXITCODE`, and a test's last native call may have failed on purpose,
# so a pass resets it.
function Complete-Test([string]$Label) {
    if ($script:failures.Count -gt 0) { throw "$Label checks: $($script:failures.Count) case(s) failed: $($script:failures -join '; ')" }
    Write-Host "$Label checks passed on PowerShell $($PSVersionTable.PSVersion)"
    $global:LASTEXITCODE = 0
}

# A stand-in program that records what it was started with. It is a real executable (on
# Windows a console program compiled here by Windows PowerShell's Add-Type, elsewhere a
# shell script), so that what it records is the argument list a program receives, after
# whatever the caller's shell did to the command line. Copies of it under other names
# play other programs. With ARGV_RECORDER_DIR set to a directory, the program <name>:
#   - appends one line per start to <name>.calls: each argument as [argument]. Two copies
#     started at the same moment both get their line in: the file is opened for the append
#     with no sharing and the open is retried for up to five seconds (a stand-in that
#     simply appended could lose a call, or fail, when two ran at once), and on Unix the
#     shell's `>>` is a single atomic append
#   - writes the bytes of <name>.stdout to stdout and of <name>.stderr to stderr, if there
#   - waits the seconds in <name>.sleep first, if there (a program that does not answer)
#   - exits with the number in <name>.exit, or 0
# <name> is its own file name without the extension. Returns $Path.
$script:argvRecorder = ''
# With a file `<name>.probe` beside its records it also appends to `<name>.seen` how it was
# started, as a program that opens a picker for a person would judge it: the value of
# WS_NONINTERACTIVE, what its input and output are (`char`: a terminal, and on Windows the
# null device too, which is what the C runtime's and Python's isatty() answer yes to),
# whether it would have opened a picker (`picker=would`: both are `char` and
# WS_NONINTERACTIVE is not 1), and its process id. It never opens one.
# `<name>.sleep-from` holding `N S` makes its Nth start and every later one wait S seconds
# (a program that does not finish, from some start on).
# `<name>.spawn` holding a program's path makes it start that program (with the one argument
# `spawned`, its own input, output and environment) and wait for it: a program that hands
# its work to another, as ws does to its Python. With `<name>.spawn-nowait` too it does not
# wait: what it started outlives it, holding its output.
function New-ArgvRecorder {
    param([Parameter(Mandatory)][string]$Path)
    $dir = Split-Path -Parent $Path
    if (-not (Test-Path -LiteralPath $dir)) { $null = New-Item -ItemType Directory -Force -Path $dir }
    if ($env:OS -ne 'Windows_NT') {
        $script = @'
#!/bin/sh
me=$(basename "$0"); me=${me%.*}
d=${ARGV_RECORDER_DIR:?}
line=''
for a in "$@"; do line="$line[$a]"; done
printf '%s\n' "$line" >>"$d/$me.calls"
if [ -f "$d/$me.probe" ]; then
  kind() { if [ -t "$1" ]; then echo char; elif [ "$(readlink "/proc/$$/fd/$1" 2>/dev/null)" = /dev/null ]; then echo null; elif [ -p "/proc/$$/fd/$1" ]; then echo pipe; else echo other; fi; }
  in=$(kind 0); out=$(kind 1); would=no
  [ "$in" = char ] && [ "$out" = char ] && [ "${WS_NONINTERACTIVE-}" != 1 ] && would=would
  printf 'noninteractive=[%s] stdin=%s stdout=%s picker=%s pid=%s\n' "${WS_NONINTERACTIVE-}" "$in" "$out" "$would" "$$" >>"$d/$me.seen"
fi
if [ -f "$d/$me.spawn" ]; then
  if [ -f "$d/$me.spawn-nowait" ]; then "$(cat "$d/$me.spawn")" spawned & else "$(cat "$d/$me.spawn")" spawned; fi
fi
[ -f "$d/$me.sleep" ] && sleep "$(cat "$d/$me.sleep")"
if [ -f "$d/$me.sleep-from" ]; then
  read -r from secs <"$d/$me.sleep-from"
  [ "$(wc -l <"$d/$me.calls")" -ge "$from" ] && sleep "$secs"
fi
[ -f "$d/$me.stdout" ] && cat "$d/$me.stdout"
[ -f "$d/$me.stderr" ] && cat "$d/$me.stderr" >&2
[ -f "$d/$me.exit" ] && exit "$(cat "$d/$me.exit")"
exit 0
'@ -replace "`r", ''
        [System.IO.File]::WriteAllText($Path, $script)
        & chmod +x $Path
        return $Path
    }
    if (-not $script:argvRecorder -or -not (Test-Path -LiteralPath $script:argvRecorder)) {
        $source = @'
using System;
using System.IO;
using System.Text;
using System.Runtime.InteropServices;
public static class ArgvRecorder {
    [DllImport("kernel32.dll")] static extern IntPtr GetStdHandle(int which);
    [DllImport("kernel32.dll")] static extern uint GetFileType(IntPtr handle);
    // What the C runtime's isatty() goes by, which is what Python's does: a character
    // device. The null device is one.
    static string Kind(int which) {
        uint t = GetFileType(GetStdHandle(which));
        return t == 2 ? "char" : t == 3 ? "pipe" : t == 1 ? "disk" : "other";
    }
    static void Append(string file, string text) {
        byte[] record = new UTF8Encoding(false).GetBytes(text);
        for (int attempt = 0; ; attempt++) {
            try {
                using (FileStream log = new FileStream(file, FileMode.Append, FileAccess.Write, FileShare.None)) { log.Write(record, 0, record.Length); }
                return;
            } catch (DirectoryNotFoundException) { throw; }
            catch (IOException) { if (attempt >= 500) { throw; } System.Threading.Thread.Sleep(10); }
        }
    }
    public static int Main(string[] args) {
        string me = Path.GetFileNameWithoutExtension(System.Diagnostics.Process.GetCurrentProcess().MainModule.FileName);
        string dir = Environment.GetEnvironmentVariable("ARGV_RECORDER_DIR");
        if (string.IsNullOrEmpty(dir)) { return 99; }
        StringBuilder line = new StringBuilder();
        foreach (string a in args) { line.Append("[").Append(a).Append("]"); }
        byte[] record = new UTF8Encoding(false).GetBytes(line.ToString() + "\n");
        string calls = Path.Combine(dir, me + ".calls");
        for (int attempt = 0; ; attempt++) {
            try {
                using (FileStream log = new FileStream(calls, FileMode.Append, FileAccess.Write, FileShare.None)) {
                    log.Write(record, 0, record.Length);
                }
                break;
            } catch (DirectoryNotFoundException) {
                return 97;   // a wrong ARGV_RECORDER_DIR is a mistake, not contention: at once
            } catch (IOException) {
                if (attempt >= 500) { return 98; }
                System.Threading.Thread.Sleep(10);
            }
        }
        if (File.Exists(Path.Combine(dir, me + ".probe"))) {
            string non = Environment.GetEnvironmentVariable("WS_NONINTERACTIVE") ?? "";
            string kin = Kind(-10), kout = Kind(-11);
            string would = (kin == "char" && kout == "char" && non != "1") ? "would" : "no";
            Append(Path.Combine(dir, me + ".seen"), "noninteractive=[" + non + "] stdin=" + kin + " stdout=" + kout + " picker=" + would + " pid=" + System.Diagnostics.Process.GetCurrentProcess().Id + "\n");
        }
        string sp = Path.Combine(dir, me + ".spawn");
        if (File.Exists(sp)) {
            System.Diagnostics.ProcessStartInfo child = new System.Diagnostics.ProcessStartInfo(File.ReadAllText(sp).Trim(), "spawned");
            child.UseShellExecute = false;
            System.Diagnostics.Process started = System.Diagnostics.Process.Start(child);
            if (!File.Exists(Path.Combine(dir, me + ".spawn-nowait"))) { started.WaitForExit(); }
        }
        string w = Path.Combine(dir, me + ".sleep");
        if (File.Exists(w)) { System.Threading.Thread.Sleep(int.Parse(File.ReadAllText(w).Trim()) * 1000); }
        string wf = Path.Combine(dir, me + ".sleep-from");
        if (File.Exists(wf)) {
            string[] parts = File.ReadAllText(wf).Trim().Split(' ');
            if (File.ReadAllLines(calls).Length >= int.Parse(parts[0])) { System.Threading.Thread.Sleep(int.Parse(parts[1]) * 1000); }
        }
        string o = Path.Combine(dir, me + ".stdout");
        if (File.Exists(o)) { byte[] b = File.ReadAllBytes(o); Stream s = Console.OpenStandardOutput(); s.Write(b, 0, b.Length); s.Flush(); }
        string e = Path.Combine(dir, me + ".stderr");
        if (File.Exists(e)) { byte[] b = File.ReadAllBytes(e); Stream s = Console.OpenStandardError(); s.Write(b, 0, b.Length); s.Flush(); }
        string x = Path.Combine(dir, me + ".exit");
        return File.Exists(x) ? int.Parse(File.ReadAllText(x).Trim()) : 0;
    }
}
'@
        $built = Join-Path ([System.IO.Path]::GetTempPath()) ("argv-recorder-$PID-" + [guid]::NewGuid().ToString('N').Substring(0, 8))
        $null = New-Item -ItemType Directory -Force -Path $built
        $exe = Join-Path $built 'argv-recorder.exe'
        $cs = Join-Path $built 'argv-recorder.cs'
        [System.IO.File]::WriteAllText($cs, $source)
        # Only Windows PowerShell's Add-Type writes a console program; pwsh's cannot.
        $ps51 = Join-Path $env:SystemRoot 'System32\WindowsPowerShell\v1.0\powershell.exe'
        $keep = $env:PSModulePath
        try {
            # pwsh's module path would stop 5.1 loading its own modules (see bootstrap.ps1).
            $env:PSModulePath = [Environment]::GetEnvironmentVariable('PSModulePath', 'Machine')
            $said = & $ps51 -NoProfile -NonInteractive -Command "Add-Type -Path '$cs' -OutputAssembly '$exe' -OutputType ConsoleApplication" 2>&1
        } finally { $env:PSModulePath = $keep }
        if (-not (Test-Path -LiteralPath $exe)) { throw "the argument recorder was not built: $said" }
        $script:argvRecorder = $exe
    }
    Copy-Item -LiteralPath $script:argvRecorder -Destination $Path -Force
    return $Path
}
