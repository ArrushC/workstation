<#
cloud.ps1: whether ws can still write a dotfile that a program like OneDrive keeps in step (a "placeholder" of the
Cloud Files interface of Windows, whole on this disk). Such a file has a reparse point that is no link. Made here with
that interface itself, in a new directory, on a GitHub-hosted runner and nowhere else. -Programs: a directory with
ws.exe and stand-in.exe. Prints what it saw, and fails only if it could not look.
#>
param([Parameter(Mandatory = $true)][string]$Programs)
Set-StrictMode -Version 2.0
$ErrorActionPreference = 'Stop'
if ($env:GITHUB_ACTIONS -ne 'true' -or $env:RUNNER_ENVIRONMENT -ne 'github-hosted') { throw 'only on a GitHub-hosted runner' }
Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
using Microsoft.Win32.SafeHandles;
public static class Cloud {
    [StructLayout(LayoutKind.Sequential)]
    public struct Registration {
        public uint StructSize;
        [MarshalAs(UnmanagedType.LPWStr)] public string ProviderName;
        [MarshalAs(UnmanagedType.LPWStr)] public string ProviderVersion;
        public IntPtr SyncRootIdentity; public uint SyncRootIdentityLength;
        public IntPtr FileIdentity; public uint FileIdentityLength;
        public Guid ProviderId;
    }
    [StructLayout(LayoutKind.Sequential)]
    public struct Policies {
        public uint StructSize;
        public ushort HydrationPrimary, HydrationModifier, PopulationPrimary, PopulationModifier;
        public uint InSync, HardLink, Management;
    }
    [DllImport("cldapi.dll", CharSet = CharSet.Unicode)]
    static extern int CfRegisterSyncRoot(string path, ref Registration registration, ref Policies policies, uint flags);
    [DllImport("cldapi.dll")]
    static extern int CfConvertToPlaceholder(SafeFileHandle file, byte[] identity, uint length, uint flags, IntPtr usn, IntPtr overlapped);
    [DllImport("cldapi.dll", CharSet = CharSet.Unicode)]
    static extern int CfUnregisterSyncRoot(string path);
    public static int Register(string path) {
        var r = new Registration { ProviderName = "ws-test", ProviderVersion = "1", ProviderId = new Guid("6f0b1f0e-2f61-4b5c-9d0e-3c1f7a2b9d11") };
        r.StructSize = (uint)Marshal.SizeOf(typeof(Registration));
        // (Whole files and whole directories: nothing is ever fetched, as nobody would answer.)
        var p = new Policies { HydrationPrimary = 2, PopulationPrimary = 3 };
        p.StructSize = (uint)Marshal.SizeOf(typeof(Policies));
        return CfRegisterSyncRoot(path, ref r, ref p, 0);
    }
    public static int Convert(SafeFileHandle file) { return CfConvertToPlaceholder(file, new byte[] { 1 }, 1, 1, IntPtr.Zero, IntPtr.Zero); }
    public static int Unregister(string path) { return CfUnregisterSyncRoot(path); }
}
'@
$plain = New-Object Text.UTF8Encoding($false)
$root = Join-Path $env:RUNNER_TEMP ('cloud-' + [Guid]::NewGuid().ToString('N').Substring(0, 8))
$home_ = Join-Path $root 'home'
$repo = Join-Path $home_ '.config\mise'
$live = Join-Path $home_ 'd'
$source = Join-Path $repo 'dotfiles\d'
foreach ($d in $live, $source, "$root\path", "$root\state", "$root\config", "$root\temp", "$root\answers") { [void][IO.Directory]::CreateDirectory($d) }
$config = Join-Path $repo 'config.toml'
[IO.File]::WriteAllText($config, "[dotfiles]`n", $plain)
[IO.File]::Copy((Join-Path $Programs 'stand-in.exe'), "$root\path\mise.exe")
$entry = @{ target = '~/d'; source = $source; mode = 'copy'; state = 'differs'; origin = @{ config = $config; config_root = $home_; source = $source } }
[IO.File]::WriteAllText("$root\answers\status.json", (@{ files = @($entry); edits = @(); history = @{} } | ConvertTo-Json -Depth 6 -Compress), $plain)
[IO.File]::WriteAllText("$root\answers\mise.rules", "dot status --json`tstatus.json`t0`n", $plain)

function Set-Synced([string]$Path) {
    $file = [IO.File]::Open($Path, 'Open', 'ReadWrite', 'None')
    try { $answer = [Cloud]::Convert($file.SafeFileHandle) } finally { $file.Dispose() }
    if ($answer -ne 0) { throw ('it could not be made a synchronised file: 0x{0:X8}' -f $answer) }
}
function Start-Ws([string]$Words) {
    $start = New-Object Diagnostics.ProcessStartInfo
    $start.FileName = Join-Path $Programs 'ws.exe'; $start.Arguments = $Words; $start.WorkingDirectory = $root
    $start.UseShellExecute = $false; $start.CreateNoWindow = $true
    $start.RedirectStandardInput = $true; $start.RedirectStandardOutput = $true; $start.RedirectStandardError = $true
    $start.EnvironmentVariables.Clear()
    $set = @{ PATH = "$root\path"; HOME = $home_; USERPROFILE = $home_; LOCALAPPDATA = "$root\temp"; APPDATA = "$root\temp"; TEMP = "$root\temp"; TMP = "$root\temp"
        WSFAKE_DIR = "$root\answers"; WS_REPO = $repo; WS_STATE_DIR = "$root\state"; WS_CONFIG_DIR = "$root\config"; WS_NONINTERACTIVE = '1'; SystemRoot = $env:SystemRoot; windir = $env:SystemRoot; SystemDrive = 'C:' }
    foreach ($key in $set.Keys) { $start.EnvironmentVariables.Add($key, $set[$key]) }
    $process = [Diagnostics.Process]::Start($start)
    $output = $process.StandardOutput.ReadToEndAsync(); $errors = $process.StandardError.ReadToEndAsync()
    $process.StandardInput.Close()
    if (-not $process.WaitForExit(60000)) { $process.Kill(); throw 'ws had not ended after 60 seconds' }
    $process.WaitForExit()
    return @{ Status = $process.ExitCode; Said = ($output.Result + $errors.Result).Replace($root, '<root>') }
}
$answer = [Cloud]::Register($live)
if ($answer -ne 0) { throw ('the directory could not be registered: 0x{0:X8}' -f $answer) }
try {
    foreach ($synced in $false, $true) {
        [IO.File]::WriteAllText("$live\a", "old, synchronised: $synced`n", $plain)
        [IO.File]::WriteAllText("$source\a", "new, synchronised: $synced`n", $plain)
        if ($synced) { Set-Synced "$live\a" }
        "== the live file is a synchronised one: $synced; its attributes, as a program of Windows sees them: $([IO.File]::GetAttributes("$live\a"))"
        # What a program outside of the Windows directory sees (ws is one): the stand-in cannot say it, so a copy of cmd.exe is asked.
        $cmd = Join-Path $root 'cmd-copy.exe'
        if (-not [IO.File]::Exists($cmd)) { [IO.File]::Copy((Join-Path $env:SystemRoot 'System32\cmd.exe'), $cmd) }
        "   the same, seen by a program elsewhere (dir /al lists what has a reparse point): $(((& $cmd /d /c "dir /al /b `"$live`"" 2>&1) | Out-String).Trim())"
        $ended = Start-Ws 'reconcile --apply ~/d/a --yes'
        "   ws reconcile --apply: status $($ended.Status); the file now: $([IO.File]::ReadAllText("$live\a").Trim())"
        $ended.Said.TrimEnd() -split "`n" | ForEach-Object { "   | $_" }
    }
} finally { [void][Cloud]::Unregister($live) }
exit 0
