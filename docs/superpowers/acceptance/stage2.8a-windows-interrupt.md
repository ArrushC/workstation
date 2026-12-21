# Stage 2.8a: the notice's interrupt on Windows, verified in a console of the test's own

Agent-operated, on the owner's instruction (2026-12-21), in an isolated scratch environment on the
Windows host. "Isolated" here means scratch directories, allow-listed environments, stand-ins and
dedicated consoles; it is not an operating-system sandbox. Results:
`docs/superpowers/specs/2026-12-07-ws-phase2-evidence.md`, "Stage 2.8a: the Windows interrupt
verification and the production-state comparison".

## What it checks

For Ctrl-C and for Ctrl-Break, with `ws status` handing over to a stand-in `mise` that answers the
event itself, it checks:
- the native child receives the intended event;
- the chain ends with the child's own status;
- nothing of the chain is left running;
- the notice (`scripts/ws/ws.py`) behaves as the released `ws.exe` started directly does.

## How

1. Build `ctrl.exe` from `ctrl.cs` with Windows PowerShell 5.1's `Add-Type -OutputType
   ConsoleApplication`, with `PSModulePath` reset to the Machine value and the paths passed as
   arguments.
2. Record production state read-only: the deployment preflight, and a per-entry manifest of
   `%LOCALAPPDATA%\workstation` by the fingerprint's own rules (stage 2.7's `manifest.py`).
3. Run `ctrl-check.ps1` (PowerShell 7.4 or later) from a scratch directory. It needs:
   - `-Shim`: the notice to test;
   - `-Binary` and `-Sha256`: a copy of the released `ws.exe`, identified by its SHA-256;
   - `-Python`: an interpreter, by its absolute path;
   - `-Exe`: the built program;
   - `-Root`: a new directory.

   Four cases run, each in a scratch world of its own. Each case's chain runs under
   `driver.exe`, started with `CREATE_NO_WINDOW`; the driver refuses unless it is alone in its
   console. It sends exactly one event: Ctrl-C to its own console, or Ctrl-Break to the chain's
   own process group. It counts the chain's processes through a job object it made.
4. Record production state again and compare the manifests. Any difference is a failure to
   investigate, except the two the owner accepted for the 2026-12-21 run, recorded in the
   evidence. No such exception applies to another run.

Nothing is typed into any console, no event reaches any other console, and nothing is ended by
name. A chain still running after its bound would be ended through the driver's own job object;
none was.

## Appendix: the sources, byte for byte

### `ctrl.cs` (SHA-256 `a5f0aac8ed7ca17c505097fb629fb69a584d801fe9b550a099e74540fc22cc1e`)

````csharp
// Stage 2.8a: the notice's interrupt on Windows, checked in a console of the test's own.
// One fixed program with two roles, chosen by the name it is started as:
//   mise.exe   the stand-in `ws status` hands over to: records its start and process id
//              (work\ready, written whole), answers Ctrl-C (exit 3) and Ctrl-Break (exit 4)
//              after half a second of "tidying up", recording which (work\seen); never
//              interrupted, it ends by itself after 60 s with 9.
//   driver.exe  started with CREATE_NO_WINDOW (a new console with no window): refuses unless
//              it is alone in that console; starts the chain (suspended, in a job object of
//              its own, then resumed), waits for work\ready, sends exactly one event (Ctrl-C to
//              its own console, group 0; or Ctrl-Break to the chain's own process group), waits
//              for the chain (bounded), then records its exit code and how many of the job's
//              processes are still there. Anything still there after the bound is ended
//              through the job this driver made (its own processes only), and that is said.
// Nothing types into a console; no event goes to any console but this one.
using System;
using System.Diagnostics;
using System.IO;
using System.Runtime.InteropServices;
using System.Text;
using System.Threading;

public static class Ctrl {
  delegate bool Handler(uint ev);

  [DllImport("kernel32.dll", SetLastError = true)] static extern bool SetConsoleCtrlHandler(Handler h, bool add);
  [DllImport("kernel32.dll", SetLastError = true)] static extern bool SetConsoleCtrlHandler(IntPtr h, bool add);
  [DllImport("kernel32.dll", SetLastError = true)] static extern bool GenerateConsoleCtrlEvent(uint ev, uint group);
  [DllImport("kernel32.dll")] static extern IntPtr GetConsoleWindow();
  [DllImport("kernel32.dll", SetLastError = true)] static extern uint GetConsoleProcessList(uint[] list, uint count);
  [DllImport("kernel32.dll", SetLastError = true, CharSet = CharSet.Unicode)] static extern IntPtr CreateJobObjectW(IntPtr attrs, string name);
  [DllImport("kernel32.dll", SetLastError = true)] static extern bool AssignProcessToJobObject(IntPtr job, IntPtr process);
  [DllImport("kernel32.dll", SetLastError = true)] static extern bool TerminateJobObject(IntPtr job, uint code);
  [DllImport("kernel32.dll", SetLastError = true)] static extern bool QueryInformationJobObject(IntPtr job, int cls, out BasicAccounting info, int size, IntPtr ret);
  [DllImport("kernel32.dll", SetLastError = true)] static extern uint ResumeThread(IntPtr thread);
  [DllImport("kernel32.dll", SetLastError = true)] static extern uint WaitForSingleObject(IntPtr h, uint ms);
  [DllImport("kernel32.dll", SetLastError = true)] static extern bool GetExitCodeProcess(IntPtr h, out uint code);
  [DllImport("kernel32.dll", SetLastError = true)] static extern bool CloseHandle(IntPtr h);
  [DllImport("kernel32.dll", SetLastError = true, CharSet = CharSet.Unicode)]
  static extern bool CreateProcessW(string app, StringBuilder cmd, IntPtr pa, IntPtr ta, bool inherit, uint flags,
    IntPtr env, string cwd, ref StartupInfo si, out ProcessInformation pi);

  [StructLayout(LayoutKind.Sequential)]
  struct BasicAccounting {
    public long TotalUserTime, TotalKernelTime, ThisPeriodTotalUserTime, ThisPeriodTotalKernelTime;
    public uint TotalPageFaultCount, TotalProcesses, ActiveProcesses, TotalTerminatedProcesses;
  }
  [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
  struct StartupInfo {
    public int cb; public string lpReserved, lpDesktop, lpTitle;
    public int dwX, dwY, dwXSize, dwYSize, dwXCountChars, dwYCountChars, dwFillAttribute, dwFlags;
    public short wShowWindow, cbReserved2; public IntPtr lpReserved2, hStdInput, hStdOutput, hStdError;
  }
  [StructLayout(LayoutKind.Sequential)] struct ProcessInformation { public IntPtr hProcess, hThread; public int dwProcessId, dwThreadId; }

  const uint CREATE_SUSPENDED = 0x4, CREATE_NEW_PROCESS_GROUP = 0x200;
  static Handler keep;
  static string work;

  static string WorkOf(string exe) {
    // <case>\bin\mise.exe or <case>\driver.exe: the case's work directory is <case>\work.
    string dir = Path.GetDirectoryName(exe);
    if (string.Equals(Path.GetFileName(dir), "bin", StringComparison.OrdinalIgnoreCase)) dir = Path.GetDirectoryName(dir);
    return Path.Combine(dir, "work");
  }

  static void WriteWhole(string path, string text) {
    string tmp = path + ".tmp";
    File.WriteAllText(tmp, text);
    File.Move(tmp, path);
  }

  public static int Main(string[] args) {
    string exe = Process.GetCurrentProcess().MainModule.FileName;
    work = WorkOf(exe);
    string me = Path.GetFileNameWithoutExtension(exe).ToLowerInvariant();
    if (me == "mise") return Standin(args);
    if (me == "driver") return Driver(args);
    Console.Error.WriteLine("ctrl: started as " + me + ": not a name this program answers to");
    return 2;
  }

  static int Standin(string[] args) {
    File.AppendAllText(Path.Combine(work, "mise.calls"), string.Join("\t", args) + "\n");
    keep = delegate(uint ev) {
      if (ev > 1) return false;   // not Ctrl-C (0) or Ctrl-Break (1): not this handler's
      Thread.Sleep(500);
      File.WriteAllText(Path.Combine(work, "seen"), ev == 0 ? "ctrl-c" : "ctrl-break");
      Environment.Exit(ev == 0 ? 3 : 4);
      return true;
    };
    SetConsoleCtrlHandler(keep, true);
    WriteWhole(Path.Combine(work, "ready"), Process.GetCurrentProcess().Id.ToString());
    Thread.Sleep(60000);
    File.WriteAllText(Path.Combine(work, "seen"), "nothing");
    return 9;
  }

  static string Quote(string a) {
    if (a.Length > 0 && a.IndexOfAny(new char[] { ' ', '\t', '"' }) < 0) return a;
    StringBuilder sb = new StringBuilder("\"");
    int slashes = 0;
    foreach (char c in a) {
      if (c == '\\') { slashes++; continue; }
      if (c == '"') { sb.Append('\\', slashes * 2 + 1); sb.Append('"'); slashes = 0; continue; }
      sb.Append('\\', slashes); slashes = 0; sb.Append(c);
    }
    sb.Append('\\', slashes * 2); sb.Append('"');
    return sb.ToString();
  }

  // driver.exe <ctrl-c|ctrl-break> <result file> <program> [args...]
  static int Driver(string[] args) {
    if (args.Length < 3) { Console.Error.WriteLine("usage: driver <ctrl-c|ctrl-break> <result> <program> [args...]"); return 2; }
    string mode = args[0], result = args[1], program = args[2];
    if (mode != "ctrl-c" && mode != "ctrl-break") return 2;
    uint[] list = new uint[64];
    uint attached = GetConsoleProcessList(list, 64);
    if (GetConsoleWindow() != IntPtr.Zero || attached != 1 || list[0] != (uint)Process.GetCurrentProcess().Id) {
      File.WriteAllText(result, "refused: not alone in a console of its own with no window (" + attached + " attached)\n");
      return 97;
    }
    StringBuilder cmd = new StringBuilder(Quote(program));
    for (int i = 3; i < args.Length; i++) { cmd.Append(' '); cmd.Append(Quote(args[i])); }
    IntPtr job = CreateJobObjectW(IntPtr.Zero, null);
    if (job == IntPtr.Zero) { File.WriteAllText(result, "error: CreateJobObject " + Marshal.GetLastWin32Error() + "\n"); return 98; }
    // Ctrl-C processed again for what is started next (as at a person's console); the
    // Ctrl-Break case's chain gets a process group of its own instead.
    if (mode == "ctrl-c") SetConsoleCtrlHandler(IntPtr.Zero, false);
    StartupInfo si = new StartupInfo();
    si.cb = Marshal.SizeOf(typeof(StartupInfo));
    ProcessInformation pi;
    uint flags = CREATE_SUSPENDED | (mode == "ctrl-break" ? CREATE_NEW_PROCESS_GROUP : 0);
    if (!CreateProcessW(null, cmd, IntPtr.Zero, IntPtr.Zero, false, flags, IntPtr.Zero, null, ref si, out pi)) {
      File.WriteAllText(result, "error: CreateProcess " + Marshal.GetLastWin32Error() + "\n"); return 98;
    }
    bool inJob = AssignProcessToJobObject(job, pi.hProcess);
    ResumeThread(pi.hThread);
    CloseHandle(pi.hThread);
    // From here this driver ignores Ctrl-C itself: the event is for the chain.
    SetConsoleCtrlHandler(IntPtr.Zero, true);
    string ready = Path.Combine(work, "ready");
    Stopwatch sw = Stopwatch.StartNew();
    while (!File.Exists(ready) && sw.ElapsedMilliseconds < 30000) {
      if (WaitForSingleObject(pi.hProcess, 0) == 0) break;
      Thread.Sleep(20);
    }
    bool wasReady = File.Exists(ready);
    Thread.Sleep(300);
    bool sent = false;
    if (wasReady) sent = mode == "ctrl-c" ? GenerateConsoleCtrlEvent(0, 0) : GenerateConsoleCtrlEvent(1, (uint)pi.dwProcessId);
    int sendError = sent ? 0 : Marshal.GetLastWin32Error();
    Stopwatch waited = Stopwatch.StartNew();
    bool ended = WaitForSingleObject(pi.hProcess, 30000) == 0;
    long ms = waited.ElapsedMilliseconds;
    uint code = 0;
    GetExitCodeProcess(pi.hProcess, out code);
    Thread.Sleep(1000);
    BasicAccounting info;
    QueryInformationJobObject(job, 1, out info, Marshal.SizeOf(typeof(BasicAccounting)), IntPtr.Zero);
    string left = "";
    if (info.ActiveProcesses > 0) {
      TerminateJobObject(job, 0xDEAD);
      left = "; ended through the job: " + info.ActiveProcesses + " still there after the bound";
    }
    string seen = File.Exists(Path.Combine(work, "seen")) ? File.ReadAllText(Path.Combine(work, "seen")) : "(none)";
    File.WriteAllText(result, "mode=" + mode + "\tready=" + wasReady + "\tsent=" + sent + (sent ? "" : "(" + sendError + ")") +
      "\tended=" + ended + "\tafter_ms=" + ms + "\texit=" + (int)code + "\tseen=" + seen + "\tin_job=" + inJob +
      "\tjob_total=" + info.TotalProcesses + "\tjob_active_after=" + info.ActiveProcesses + left + "\n");
    CloseHandle(pi.hProcess);
    CloseHandle(job);
    return 0;
  }
}
````

### `ctrl-check.ps1` (SHA-256 `c8e702e6da5807ad58c82b8309658965940871ed0b03b6ca09640aa8174e84f4`)

````powershell
#Requires -Version 7.4
# Stage 2.8a: the notice's interrupt on Windows. Four cases, each in a scratch world of its own:
# Ctrl-C and Ctrl-Break, each sent to (a) the released ws.exe started directly and (b) the
# notice (Python, by its absolute path) started the same way, both running `ws status`, which
# hands over to the stand-in mise. Each case's chain runs under driver.exe in a console of its
# own with no window (CREATE_NO_WINDOW); the driver refuses unless it is alone there. Nothing is
# typed into any console, and no event reaches any other console. Writes only under -Root.
param(
    [Parameter(Mandatory)][string]$Shim,
    [Parameter(Mandatory)][string]$Binary,
    [Parameter(Mandatory)][string]$Sha256,
    [Parameter(Mandatory)][string]$Python,
    [Parameter(Mandatory)][string]$Exe,       # ctrl.exe, built from ctrl.cs
    [Parameter(Mandatory)][string]$Root
)
$ErrorActionPreference = 'Stop'
if (Test-Path -LiteralPath $Root) { "STOP: $Root exists"; exit 3 }
if ((Get-FileHash -LiteralPath $Binary -Algorithm SHA256).Hash.ToLower() -ne $Sha256) { 'STOP: the binary is not the released one'; exit 3 }
$null = New-Item -ItemType Directory -Path $Root
$results = [Collections.Generic.List[string]]::new()
function Check([bool]$ok, [string]$what) { $results.Add($(if ($ok) { "PASS: $what" } else { "FAIL: $what" })) }
$seen = @{}
foreach ($case in @(
        @{ name = 'direct-ctrl-c'; mode = 'ctrl-c'; shim = $false }, @{ name = 'shim-ctrl-c'; mode = 'ctrl-c'; shim = $true },
        @{ name = 'direct-ctrl-break'; mode = 'ctrl-break'; shim = $false }, @{ name = 'shim-ctrl-break'; mode = 'ctrl-break'; shim = $true })) {
    $c = Join-Path $Root $case.name
    foreach ($d in 'bin', 'local\workstation\bin', 'home', 'state', 'cfg', 'tmp', 'work') { $null = New-Item -ItemType Directory -Path "$c\$d" -Force }
    Copy-Item -LiteralPath $Exe -Destination "$c\bin\mise.exe"
    Copy-Item -LiteralPath $Exe -Destination "$c\driver.exe"
    Copy-Item -LiteralPath $Binary -Destination "$c\local\workstation\bin\ws.exe"
    $chain = if ($case.shim) { @($Python, '-I', $Shim, 'status') } else { @("$c\local\workstation\bin\ws.exe", 'status') }
    $psi = [Diagnostics.ProcessStartInfo]::new("$c\driver.exe")
    foreach ($a in @($case.mode, "$c\result.txt") + $chain) { $psi.ArgumentList.Add($a) }
    $psi.UseShellExecute = $false; $psi.CreateNoWindow = $true
    $psi.RedirectStandardOutput = $true; $psi.RedirectStandardError = $true; $psi.RedirectStandardInput = $true
    $psi.WorkingDirectory = "$c\home"
    $psi.Environment.Clear()
    $allow = @{
        SystemRoot = $env:SystemRoot; windir = $env:windir; SystemDrive = $env:SystemDrive; PATHEXT = $env:PATHEXT; ComSpec = $env:ComSpec
        PATH = "$c\bin"; USERPROFILE = "$c\home"; HOME = "$c\home"; LOCALAPPDATA = "$c\local"; APPDATA = "$c\home"
        TEMP = "$c\tmp"; TMP = "$c\tmp"; WS_STATE_DIR = "$c\state"; WS_CONFIG_DIR = "$c\cfg"
    }
    foreach ($k in $allow.Keys) { $psi.Environment[$k] = $allow[$k] }
    $p = [Diagnostics.Process]::Start($psi)
    $p.StandardInput.Close()
    $out = $p.StandardOutput.ReadToEndAsync(); $err = $p.StandardError.ReadToEndAsync()
    if (-not $p.WaitForExit(90000)) { try { $p.Kill() } catch { }; $results.Add("FAIL: $($case.name): the driver did not end within 90 s (ended through its handle)"); continue }
    $p.WaitForExit()
    $line = if (Test-Path -LiteralPath "$c\result.txt") { (Get-Content -LiteralPath "$c\result.txt" -Raw).Trim() } else { '(no result)' }
    $fields = @{}; foreach ($kv in $line -split "`t") { $k, $v = $kv -split '=', 2; $fields[$k] = $v }
    $calls = if (Test-Path -LiteralPath "$c\work\mise.calls") { (Get-Content -LiteralPath "$c\work\mise.calls" -Raw).Trim() } else { '(none)' }
    $seen[$case.name] = $fields
    $results.Add("INFO: $($case.name): driver exit $($p.ExitCode); $line; mise asked: [$calls]; chain stdout: [$($out.Result.Trim())]; chain stderr: [$(($err.Result.Trim()) -replace "`r?`n", ' | ')]")
    $want = if ($case.mode -eq 'ctrl-c') { 3 } else { 4 }
    Check ($p.ExitCode -eq 0 -and $fields.ready -eq 'True' -and $fields.sent -eq 'True') "$($case.name): the driver ran alone in its console, the child was ready, the event was sent"
    Check ($fields.seen -eq $case.mode) "$($case.name): the native child received the $($case.mode) (it says: $($fields.seen))"
    Check ($fields.ended -eq 'True' -and [int]$fields.exit -eq $want) "$($case.name): the chain ended with the child's own status $want (got $($fields.exit))"
    Check ($fields.in_job -eq 'True' -and $fields.job_active_after -eq '0') "$($case.name): nothing of the chain is still running ($($fields.job_total) started, $($fields.job_active_after) left)"
    if ($case.shim) { Check ($err.Result -like "*ws: this shell's ws is from before an update*") "$($case.name): the notice said its one line" }
}
foreach ($m in 'ctrl-c', 'ctrl-break') {
    $d = $seen["direct-$m"]; $s = $seen["shim-$m"]
    if ($d -and $s) { Check ($d.exit -eq $s.exit -and $d.seen -eq $s.seen) "${m}: the notice ends as the binary started directly does (exit $($s.exit) and $($d.exit), the child saw $($s.seen) and $($d.seen))" }
}
$results | ForEach-Object { $_ }
$f = @($results | Where-Object { $_ -like 'FAIL*' }).Count
$n = @($results | Where-Object { $_ -like 'PASS*' -or $_ -like 'FAIL*' }).Count
"verdict: $(if ($f) { "FAIL ($f of $n)" } else { "PASS (all $n)" })"
````
