<#
ws-031-writes.ps1: whether the endpoint protection of this PC gets in the way of the way in which ws
0.3.1 replaces its files. For Windows PowerShell 5.1. Run it by hand, from an ordinary (not an
administrator's) prompt, with the directory that holds the two programs of the candidate:

    powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\ws-031-writes.ps1 -Candidate <directory>

and, once the results have been looked at, with the directory that it named:

    powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\ws-031-writes.ps1 -Remove <directory>

What it does, all of it in one new directory in AppData\Local\Temp of your profile (where that is
comes from Windows' own list of profiles; no variable of this window is asked):
  1. copies the candidate's ws.exe and a stand-in for mise there, downloads the released ws 0.3.0 to
     compare with (or takes its archive from you: -ReleasedArchive), and holds each of them to the
     SHA-256 written below, before anything is started;
  2. makes worlds with made-up projects, a made-up dotfile and state directories of their own: for the
     candidate, for 0.3.0, and for the control;
  3. the control, before anything is counted: after writes that went well, a program that writes nothing
     and says 0 takes the place of ws for one write of each kind. If one of those is not noticed, the
     script stops: it could not measure anything;
  4. a hundred times each, in turn: `ws open --cd` of a project that ws has not opened yet (replaces the
     registry), `ws reconcile` (replaces a dotfile and the index, and makes a content and a backup), and
     for the candidate `ws baseline put-back` (puts the index back);
  5. for every one of them reads what is there before and after, and compares: the registry has just that
     project more, and each other entry as it was; the dotfile, the stored content and the one new backup
     are byte by byte (by SHA-256) what they were to be. A run that says 0 and wrote something else, or
     nothing, is wrong;
  6. counts what was left or kept, and prints a report to be sent back, with a result for each of the two.

It ends with 0 if all went well, 1 if a write of the candidate went wrong, 2 if only writes of 0.3.0 did,
and 3 if it stopped.

What it does not do: install, update or activate anything; start mise, or the ws that is installed
here; read or write your settings, your checkout, your dotfiles or what ws keeps for you; write to the
Windows registry; ask for administrator's rights; change the endpoint protection or go around it. If
that refuses a program, the script stops and says so. It removes nothing: only `-Remove` does, by
itself, and only the one directory that it made (its place, its name, its note and every link on the
way are looked at first).

The figures: of an even number of times the median is the mean of the two in the middle; the p95 is the
nearest rank (of 100, the 95th in order of size). Both are tried on the numbers from 1 to 100 first.

What is started gets an environment made here, with nothing of yours in it. That is no sandbox.
The report has no name of this PC, of you, or of a path in it. (out\failed-*.txt, if there are any,
have paths in them: look at them before you send one.)
#>
[CmdletBinding(DefaultParameterSetName = 'Measure')]
param(
    [Parameter(ParameterSetName = 'Measure', Mandatory = $true)][string]$Candidate,
    [Parameter(ParameterSetName = 'Measure')][string]$ReleasedArchive = '',
    [Parameter(ParameterSetName = 'Remove', Mandatory = $true)][string]$Remove
)
Set-StrictMode -Version 2.0
$ErrorActionPreference = 'Stop'
if ($ExecutionContext.SessionState.LanguageMode -ne 'FullLanguage') {
    'STOP: PowerShell is held to its constrained mode here, in which this script cannot work: nothing was done'
    exit 3
}
if ($PSVersionTable.PSVersion.Major -ne 5) {
    'STOP: this script is for Windows PowerShell 5.1: start it with powershell.exe. Nothing was done'
    exit 3
}
# PowerShell's own modules only, whatever this window has in PSModulePath. (So nothing above this line
# uses a command that comes from a module; Set-StrictMode is built in.)
$env:PSModulePath = $PSHOME + [IO.Path]::DirectorySeparatorChar + 'Modules'

# (Filled in for one build of the candidate, and never changed afterwards: another build is another script.)
$CandidateSays = '@SAYS@'
$CandidateSum = '@WS@'
$CandidateBuilt = '@BUILT@'
$StandInSum = '@STANDIN@'
$Released = @{
    Url     = 'https://github.com/ArrushC/workstation/releases/download/ws-v0.3.0/ws-0.3.0-x86_64-pc-windows-msvc.zip'
    Archive = '3e37a8d6b45265270d879ab7a477d806f83aff3cc7638d8fb97f29cc73fe481f'
    Program = 'ba032b6a6a430b23335720431ec3d3abb93cde600ddcc92ba759f97abfbc3f99'
    Says    = 'ws 0.3.0 (e5c6648b3902)'
}
$Runs = 100
$Invariant = [Globalization.CultureInfo]::InvariantCulture
$Plain = New-Object Text.UTF8Encoding($false)

function Get-Sha256([byte[]]$Bytes) {
    $sha = [Security.Cryptography.SHA256]::Create()
    try { return ([BitConverter]::ToString($sha.ComputeHash($Bytes)) -replace '-', '').ToLowerInvariant() } finally { $sha.Dispose() }
}

# To the screen, and never into what a function returns.
function Show([string]$Line) { [Console]::Out.WriteLine($Line) }

# (A trap holds for the whole script, wherever it stands: also before there is a report.)
$ready = $false
trap {
    $line = $_.InvocationInfo.ScriptLineNumber
    if ($ready) { Stop-Here "an error that was not expected, at line $line" $_.Exception.Message }
    Show "STOP, at line ${line}: $($_.Exception.Message)"
    exit 3
}

function Get-ProgramOf($Process) { try { return [string]$Process.MainModule.FileName } catch { return '' } }

# Where this works: in the profile that Windows has on its list for this account. (Not TEMP or another
# variable of this window; and GetFolderPath goes by USERPROFILE, so it is not asked either.)
function Get-ProfileTemp {
    $account = [Security.Principal.WindowsIdentity]::GetCurrent().User.Value
    $machine = [Microsoft.Win32.RegistryKey]::OpenBaseKey([Microsoft.Win32.RegistryHive]::LocalMachine, [Microsoft.Win32.RegistryView]::Registry64)
    $key = $machine.OpenSubKey("SOFTWARE\Microsoft\Windows NT\CurrentVersion\ProfileList\$account")
    if (-not $key) { throw 'this account is not on the list of profiles of Windows' }
    $directory = [string]$key.GetValue('ProfileImagePath', '', [Microsoft.Win32.RegistryValueOptions]::DoNotExpandEnvironmentNames)
    if ($directory -notmatch '\A[A-Za-z]:\\[^%]+\z') { throw 'the list of profiles of Windows has no plain path on a drive for this account' }
    return Join-Path ([IO.Path]::GetFullPath($directory)) 'AppData\Local\Temp'
}

function Test-Link([string]$Path) { return [bool]([IO.File]::GetAttributes($Path) -band [IO.FileAttributes]::ReparsePoint) }

# The first link from a path up to its drive, or nothing. What cannot be looked at is an error.
function Find-Link([string]$Path) {
    for ($on = New-Object IO.DirectoryInfo($Path); $on.Parent; $on = $on.Parent) { if (Test-Link $on.FullName) { return $on.FullName } }
    return ''
}

# That directory, held to the same before anything is made in it and before anything is removed.
function Get-Base {
    $base = Get-ProfileTemp
    if (-not [IO.Directory]::Exists($base)) { throw 'the profile of this account has no AppData\Local\Temp' }
    if ($base.StartsWith('\\') -or (New-Object IO.DriveInfo([IO.Path]::GetPathRoot($base))).DriveType -ne [IO.DriveType]::Fixed) { throw 'the Temp directory is not on a local drive' }
    if ($base -match '["''`$]') { throw 'the path of the Temp directory has a character in it that the timer cannot be given' }
    if (Find-Link $base) { throw 'there is a link on the way to the Temp directory' }
    return $base
}

# Everything in a directory, itself first; a link is an error, and is never followed.
function Get-Everything([string]$Top) {
    $found = New-Object Collections.Generic.List[IO.FileSystemInfo]
    $next = New-Object Collections.Generic.Queue[string]
    $next.Enqueue($Top)
    while ($next.Count) {
        $directory = New-Object IO.DirectoryInfo($next.Dequeue())
        if (Test-Link $directory.FullName) { throw "a link, which is not followed: $($directory.FullName)" }
        $found.Add($directory)
        foreach ($path in [IO.Directory]::GetFiles($directory.FullName)) {
            $file = New-Object IO.FileInfo($path)
            if (Test-Link $path) { throw "a link, which is not followed: $path" }
            $found.Add($file)
        }
        foreach ($path in [IO.Directory]::GetDirectories($directory.FullName)) { $next.Enqueue($path) }
    }
    return , $found
}

# --- the cleanup ---------------------------------------------------------------------------------
if ($PSCmdlet.ParameterSetName -eq 'Remove') {
    $target = [IO.Path]::GetFullPath($Remove).TrimEnd([IO.Path]::DirectorySeparatorChar)
    $name = [IO.Path]::GetFileName($target)
    $kept = $null
    try { $base = Get-Base } catch { $kept = $_.Exception.Message }
    if (-not $kept) {
        if ([IO.Path]::GetDirectoryName($target) -ne $base) { $kept = 'it is not directly in the directory that this script works in' }
        elseif ($name -notmatch '\Aws-031-writes-[0-9a-f]{8}\z') { $kept = 'its name is not one that this script gives' }
        elseif (-not [IO.Directory]::Exists($target)) { $kept = 'there is no such directory' }
        elseif (-not [IO.File]::Exists((Join-Path $target 'made-by-ws-031-writes.txt'))) { $kept = 'the note that this script leaves in its directory is not there' }
    }
    if (-not $kept) {
        $inside = $target + [IO.Path]::DirectorySeparatorChar
        $running = @(Get-Process | Where-Object { (Get-ProgramOf $_).StartsWith($inside, [StringComparison]::OrdinalIgnoreCase) })
        if ($running.Count) { $kept = "$($running.Count) program(s) in it are still running" }
    }
    if (-not $kept) { try { $all = Get-Everything $target } catch { $kept = $_.Exception.Message } }
    if ($kept) {
        Show "KEPT, nothing was removed: $kept"
        exit 3
    }
    # The files, then the directories from the innermost out, each by itself; and once all that is
    # gone, the note and the directory that it is in (so a cleanup that was held up can be run again).
    $note = Join-Path $target 'made-by-ws-031-writes.txt'
    $files = @($all | Where-Object { $_ -is [IO.FileInfo] -and $_.FullName -ne $note })
    $directories = @($all | Where-Object { $_ -is [IO.DirectoryInfo] -and $_.FullName -ne $target } | Sort-Object { $_.FullName.Length } -Descending)
    $left = 0
    foreach ($entry in ($files + $directories + @((New-Object IO.FileInfo($note)), (New-Object IO.DirectoryInfo($target))))) {
        if ($left -and ($entry.FullName -eq $note -or $entry.FullName -eq $target)) { continue }
        for ($try = 1; $try -le 10; $try++) {
            # Right before every attempt, the later ones too: this process goes to stand in the directory
            # that the entry is in, and then the whole way is looked at, from the entry up to the drive.
            # While a process stands in a directory, Windows lets nobody move or remove that one or one
            # above it, so none of them can be exchanged for a link between the look and the deletion.
            # (An entry that is itself replaced by a link does no harm: the link is removed, and not
            # what it leads to.)
            # WHAT IS LEFT is a program that may write here and that acts between the look and the
            # deletion. It could empty the directory that the entry is in and make that a link where it
            # is. Or, with a link in place before the first of these two steps and gone before the
            # second, put it back. Then what has the entry's name where the link leads is removed, one
            # file or one empty directory; and if the link is still there, the next look ends this.
            # To close that takes calls that .NET does not have: opening each entry without following a
            # link, and deleting it by that handle.
            $found = ''
            try {
                [IO.Directory]::SetCurrentDirectory([IO.Path]::GetDirectoryName($entry.FullName))
                $link = Find-Link $entry.FullName
                if ($link) { $found = "there is a link now: $link" }
            } catch { $found = "the way to it cannot be looked at: $($entry.FullName): $($_.Exception.Message)" }
            if ($found) {
                Show "KEPT, what is left of it: $found"
                exit 3
            }
            try { $entry.Delete(); break } catch {
                # (The endpoint protection can hold a file for a moment.)
                if ($try -eq 10) { $left++; Show "left: $($entry.FullName): $($_.Exception.Message)" } else {
                    [IO.Directory]::SetCurrentDirectory($base)
                    Start-Sleep -Milliseconds 200
                }
            }
        }
    }
    if ($left) { exit 3 }
    Show "removed: $target ($($all.Count) entries)"
    exit 0
}

# --- the directory -------------------------------------------------------------------------------
try { $base = Get-Base } catch {
    Show "STOP: $($_.Exception.Message): nothing was made"
    exit 3
}
$drive = New-Object IO.DriveInfo([IO.Path]::GetPathRoot($base))
$root = Join-Path $base ('ws-031-writes-' + [Guid]::NewGuid().ToString('N').Substring(0, 8))
if ([IO.Directory]::Exists($root) -or [IO.File]::Exists($root)) { throw 'the new directory is there already' }
$at = @{}
foreach ($name in 'get', 'bin', 'out') { $at[$name] = Join-Path $root $name }
[void][IO.Directory]::CreateDirectory($root)
[IO.File]::WriteAllText((Join-Path $root 'made-by-ws-031-writes.txt'), "Made by ws-031-writes.ps1. Remove it with: -Remove `"$root`"`r`n", $Plain)
foreach ($name in $at.Keys) { [void][IO.Directory]::CreateDirectory($at[$name]) }
Show "working in $root"

$report = New-Object Collections.Generic.List[string]
function Add-Line([string]$Line) {
    $report.Add($Line)
    Show $Line
}
function Save-Report { [IO.File]::WriteAllLines((Join-Path $at.out 'report.txt'), $report.ToArray(), $Plain) }
function Stop-Here([string]$Why, [string]$Detail = '') {
    Add-Line "STOP: $Why"
    Save-Report
    if ($Detail) { Show "(not in the report) $Detail" }
    Show ''
    Show "Nothing more was started. What there is stays in $root; to remove it, run this script with -Remove `"$root`""
    exit 3
}
$ready = $true

# --- the three programs --------------------------------------------------------------------------
[Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12
[void][Reflection.Assembly]::LoadWithPartialName('System.IO.Compression')
[void][Reflection.Assembly]::LoadWithPartialName('System.IO.Compression.FileSystem')

function Copy-Program([string]$From, [string]$Name, [string]$Sum) {
    $path = Join-Path $at.bin $Name
    try {
        [IO.File]::Copy([IO.Path]::GetFullPath($From), $path)
        $is = Get-Sha256 ([IO.File]::ReadAllBytes($path))
    } catch { Stop-Here "$Name could not be copied and read (does the endpoint protection hold it?)" $_.Exception.Message }
    if ($is -ne $Sum) { Stop-Here "$Name is not the one that this script is for: nothing was started" }
    return $path
}
$candidateProgram = Copy-Program (Join-Path $Candidate 'ws.exe') 'candidate-ws.exe' $CandidateSum
$standInProgram = Copy-Program (Join-Path $Candidate 'stand-in.exe') 'stand-in.exe' $StandInSum
$archive = Join-Path $at.get ([IO.Path]::GetFileName(([Uri]$Released.Url).AbsolutePath))
try {
    if ($ReleasedArchive) { [IO.File]::Copy([IO.Path]::GetFullPath($ReleasedArchive), $archive) }
    else {
        Show "downloading $($Released.Url)"
        $client = New-Object Net.WebClient
        try { $client.DownloadFile($Released.Url, $archive) } finally { $client.Dispose() }
    }
} catch { Stop-Here "the released 0.3.0 could not be had. You can download it in a browser from $($Released.Url) and give its path: -ReleasedArchive" $_.Exception.Message }
if ((Get-Sha256 ([IO.File]::ReadAllBytes($archive))) -ne $Released.Archive) { Stop-Here 'the archive of 0.3.0 is not the published one: nothing was started' }
$unpacked = Join-Path $at.get 'ws.exe'
$zip = [IO.Compression.ZipFile]::OpenRead($archive)
try { [IO.Compression.ZipFileExtensions]::ExtractToFile($zip.GetEntry('ws.exe'), $unpacked, $false) } finally { $zip.Dispose() }
$releasedProgram = Copy-Program $unpacked 'released-ws.exe' $Released.Program

# --- a world for each of the two ws --------------------------------------------------------------
$windows = [IO.Path]::GetDirectoryName([Environment]::SystemDirectory)
$inside = $root + [IO.Path]::DirectorySeparatorChar
$worlds = New-Object Collections.Generic.List[hashtable]
function New-World([string]$Name, [string]$Program) {
    $top = Join-Path $root "$Name-$(1 + @($worlds | Where-Object { $_.Name -eq $Name }).Count)"
    $world = @{ Name = $Name; Program = $Program; Top = $top; Opens = 0; Reconciles = 0; }
    foreach ($part in 'path', 'home', 'state', 'config', 'temp', 'run', 'local', 'roaming', 'xdg', 'answers') {
        $world[$part] = Join-Path $top $part
        [void][IO.Directory]::CreateDirectory($world[$part])
    }
    $world.repo = Join-Path $world.home '.config\mise'
    $world.live = Join-Path $world.home 'd\a'
    $world.source = Join-Path $world.repo 'dotfiles\d\a'
    foreach ($file in $world.live, $world.source) {
        [void][IO.Directory]::CreateDirectory([IO.Path]::GetDirectoryName($file))
        [IO.File]::WriteAllText($file, "first`n", $Plain)
    }
    # mise is a stand-in: it answers `mise dot status --json` with one made-up entry, and changes nothing.
    [IO.File]::Copy($standInProgram, (Join-Path $world.path 'mise.exe'))
    $config = Join-Path $world.repo 'config.toml'
    [IO.File]::WriteAllText($config, "[dotfiles]`n", $Plain)
    $entry = @{
        target = '~/d'; source = [IO.Path]::GetDirectoryName($world.source); mode = 'copy'; state = 'differs'
        origin = @{ config = $config; config_root = $world.home; source = [IO.Path]::GetDirectoryName($world.source) }
    }
    [IO.File]::WriteAllText((Join-Path $world.answers 'status.json'), (@{ files = @($entry); edits = @(); history = @{} } | ConvertTo-Json -Depth 6 -Compress), $Plain)
    [IO.File]::WriteAllText((Join-Path $world.answers 'mise.rules'), "dot status --json`tstatus.json`t0`n", $Plain)
    # The whole environment of everything that is started: nothing of this window's is passed on.
    $set = @{
        PATH = $world.path; HOME = $world.home; USERPROFILE = $world.home; LOCALAPPDATA = $world.local; APPDATA = $world.roaming
        TEMP = $world.temp; TMP = $world.temp; TMPDIR = $world.temp; WSFAKE_DIR = $world.answers
        WS_REPO = $world.repo; WS_STATE_DIR = $world.state; WS_CONFIG_DIR = $world.config
        XDG_STATE_HOME = $world.xdg; XDG_CONFIG_HOME = $world.xdg; XDG_DATA_HOME = $world.xdg; XDG_CACHE_HOME = $world.xdg
    }
    foreach ($key in $set.Keys) { if (-not $set[$key].StartsWith($inside)) { Stop-Here "$key does not lead into the new directory: nothing was started" } }
    $set.WS_NONINTERACTIVE = '1'
    $set.SystemRoot = $windows; $set.windir = $windows; $set.SystemDrive = [IO.Path]::GetPathRoot($windows).TrimEnd('\')
    $world.set = $set
    $worlds.Add($world)
    return $world
}

# Starts ws in one of the two worlds, with its input closed and its output on a pipe, and a limit.
function Start-Ws([hashtable]$World, [string]$Words) {
    $start = New-Object Diagnostics.ProcessStartInfo
    $start.FileName = $World.Program
    $start.Arguments = $Words
    $start.WorkingDirectory = $World.run
    $start.UseShellExecute = $false
    $start.CreateNoWindow = $true
    $start.RedirectStandardInput = $true
    $start.RedirectStandardOutput = $true
    $start.RedirectStandardError = $true
    $start.EnvironmentVariables.Clear()
    foreach ($key in $World.set.Keys) { $start.EnvironmentVariables.Add($key, $World.set[$key]) }
    if ($start.EnvironmentVariables.Count -ne $World.set.Count) { Stop-Here 'the environment is not the one that was made here: nothing was started' }
    $process = New-Object Diagnostics.Process
    $process.StartInfo = $start
    $watch = [Diagnostics.Stopwatch]::StartNew()
    try { [void]$process.Start() } catch { Stop-Here "$($World.Name): ws could not be started (does the endpoint protection refuse it?)" $_.Exception.Message }
    $output = $process.StandardOutput.ReadToEndAsync()
    $errors = $process.StandardError.ReadToEndAsync()
    $process.StandardInput.Close()
    if (-not $process.WaitForExit(60000)) {
        # Ends what was started here, by its handle, and nothing else.
        try { $process.Kill() } catch { Write-Verbose "it had ended: $_" }
        Stop-Here "$($World.Name): ws $($Words.Split(' ')[0]) had not ended after 60 seconds, and was ended"
    }
    $process.WaitForExit()
    $watch.Stop()
    return @{ Status = $process.ExitCode; Said = $output.Result + $errors.Result; Ms = $watch.Elapsed.TotalMilliseconds }
}

# --- one write of each kind, and what is there afterwards ----------------------------------------
$made = @{}
function Get-Same([byte[]]$One, [byte[]]$Other) { return (Get-Sha256 $One) -eq (Get-Sha256 $Other) }
function Read-Json([string]$Path) { return [IO.File]::ReadAllText($Path, $Plain) | ConvertFrom-Json }

# The registry as it is: each entry as text, what else is in it, and the sum of all of it.
function Get-Registry([hashtable]$World) {
    $is = @{ Entries = @{}; Rest = ''; Sum = '' }
    $path = Join-Path $World.state 'workspaces.json'
    if (-not [IO.File]::Exists($path)) { return $is }
    $bytes = [IO.File]::ReadAllBytes($path)
    $is.Sum = Get-Sha256 $bytes
    $all = $Plain.GetString($bytes) | ConvertFrom-Json
    foreach ($one in $all.workspaces.PSObject.Properties) { $is.Entries.Add($one.Name, ($one.Value | ConvertTo-Json -Compress)) }
    $is.Rest = @($all.PSObject.Properties | Where-Object { $_.Name -ne 'workspaces' } | ForEach-Object { "$($_.Name)=$($_.Value)" }) -join ';'
    return $is
}

# `ws open --cd` of a project that this ws has never opened: the registry is replaced. That very write is the
# only thing that can have put the project there (the times in the registry are whole seconds: they do not
# tell two writes of one second apart), and every other entry has to be what it was.
function Test-Open([hashtable]$World, [int]$N) {
    $World.Opens++
    $project = Join-Path $World.home "projects\p$($World.Opens)"
    [void][IO.Directory]::CreateDirectory((Join-Path $project '.git'))
    $before = Get-Registry $World
    $from = [DateTime]::UtcNow
    $ended = Start-Ws $World "open --cd -- `"$project`""
    $until = [DateTime]::UtcNow
    $wrong = @()
    if ($ended.Status -ne 0) { $wrong += "status $($ended.Status)" }
    try {
        $now = Get-Registry $World
        if ($now.Sum -eq $before.Sum) { $wrong += 'the registry is the one from before: nothing was written' }
        $new = @($now.Entries.Keys | Where-Object { -not $before.Entries.ContainsKey($_) })
        if ($new.Count -ne 1) { $wrong += "$($new.Count) new entries instead of one" }
        else {
            $mine = $now.Entries[$new[0]] | ConvertFrom-Json
            if ($mine.path -ne $project) { $wrong += 'the new entry is not the one of the project' }
            $opened = [DateTimeOffset]::Parse($mine.opened, $Invariant).UtcDateTime
            if ($opened -lt $from.AddSeconds(-1) -or $opened -gt $until) { $wrong += 'the new entry has a time from before or after this run' }
        }
        $others = @($before.Entries.Keys | Where-Object { $now.Entries[$_] -cne $before.Entries[$_] })
        if ($others.Count) { $wrong += "$($others.Count) of the $($before.Entries.Count) entries from before are changed or gone" }
        if ($before.Sum -and $now.Rest -cne $before.Rest) { $wrong += 'what else is in the registry is changed' }
    } catch { $wrong += "the registry cannot be read: $($_.Exception.GetType().Name)" }
    return @{ Ended = $ended; Wrong = $wrong }
}

# `ws reconcile`, in turn: the live file goes to the repository, the repository's to the live one. The
# dotfile and the index are replaced, a content and a backup are made.
function Test-Reconcile([hashtable]$World, [int]$N) {
    $World.Reconciles++
    $new = $Plain.GetBytes("write $N of $($World.Name)`n" + ("0123456789abcdef $N`n" * 200))
    if ($World.Reconciles % 2) { $from = $World.live; $to = $World.source; $words = '--record' } else { $from = $World.source; $to = $World.live; $words = '--apply' }
    $old = [IO.File]::ReadAllBytes($to)
    [IO.File]::WriteAllBytes($from, $new)
    $backups = Join-Path $World.state 'dotfiles\backups'
    $before = @(if ([IO.Directory]::Exists($backups)) { [IO.Directory]::GetDirectories($backups) })
    $ended = Start-Ws $World "reconcile $words ~/d/a --yes"
    $wrong = @()
    if ($ended.Status -ne 0) { $wrong += "status $($ended.Status)" }
    try {
        $now = [IO.File]::ReadAllBytes($to)
        if (-not (Get-Same $now $new)) { if (Get-Same $now $old) { $wrong += 'the file is still the old one' } else { $wrong += 'the file is neither the old nor the new one' } }
    } catch { $wrong += "the file cannot be read: $($_.Exception.GetType().Name)" }
    try {
        $sum = Get-Sha256 $new
        $store = Join-Path $World.state 'dotfiles'
        if ((Read-Json (Join-Path $store 'baseline.json')).files.'d/a'.sha256 -ne $sum) { $wrong += 'the index does not have the new content' }
        elseif (-not (Get-Same ([IO.File]::ReadAllBytes((Join-Path $store "blobs\$sum"))) $new)) { $wrong += 'the stored content is not the new one' }
    } catch { $wrong += "the index or the content cannot be read: $($_.Exception.GetType().Name)" }
    # The one new backup: of the file that was replaced, with what it had. (ws keeps the newest 50.)
    try {
        $sets = @(if ([IO.Directory]::Exists($backups)) { [IO.Directory]::GetDirectories($backups) })
        $fresh = @($sets | Where-Object { $before -notcontains $_ })
        if ($fresh.Count -ne 1 -or $sets.Count -ne [Math]::Min($before.Count + 1, 50)) { $wrong += "$($fresh.Count) new backups instead of one, and $($sets.Count) after $($before.Count)" }
        else {
            $lines = @([IO.File]::ReadAllLines((Join-Path $fresh[0] 'MANIFEST.tsv'), $Plain))
            $fields = $lines[0].Split("`t")
            if ($lines.Count -ne 1 -or $fields[0] -ne $to) { $wrong += 'the backup does not name the file that was replaced' }
            elseif (-not $fields[1].StartsWith($fresh[0] + '\') -or -not (Get-Same ([IO.File]::ReadAllBytes($fields[1])) $old)) { $wrong += 'the backup is not what the file had before' }
        }
    } catch { $wrong += "the backup cannot be read: $($_.Exception.GetType().Name)" }
    return @{ Ended = $ended; Wrong = $wrong }
}

# `ws baseline put-back`: the index is put under the name of one that was to replace it, and put back.
function Test-PutBack([hashtable]$World, [int]$N) {
    $index = Join-Path $World.state 'dotfiles\baseline.json'
    $left = Join-Path $World.state 'dotfiles\.baseline.json.ws-tmp-1'
    # (In a new world there is no index yet: one is made, by a write that is not counted.)
    if (-not [IO.File]::Exists($index)) { [void](Test-Reconcile $World $N) }
    if (-not [IO.File]::Exists($index)) { return @{ Ended = $null; Wrong = @('there is no index that could be put back') } }
    $was = [IO.File]::ReadAllBytes($index)
    [IO.File]::Move($index, $left)
    $ended = Start-Ws $World "baseline put-back $(Get-Sha256 $was)"
    $wrong = @()
    if ($ended.Status -ne 0) { $wrong += "status $($ended.Status)" }
    try { if (-not (Get-Same ([IO.File]::ReadAllBytes($index)) $was)) { $wrong += 'the index is another one' } } catch { $wrong += "the index cannot be read: $($_.Exception.GetType().Name)" }
    try { if (-not (Get-Same ([IO.File]::ReadAllBytes($left)) $was)) { $wrong += 'what it was copied from is another one' } } catch { $wrong += 'what it was copied from cannot be read' }
    # (Out of the way for the next one; not removed. And if the index is not there, it is put there.)
    [IO.File]::Move($left, (Join-Path $at.out "put-back-$($World.Name)-$N.json"))
    if (-not [IO.File]::Exists($index)) { [IO.File]::WriteAllBytes($index, $was) }
    return @{ Ended = $ended; Wrong = $wrong }
}

# Counts a run, and says which world the next one of that ws is to have.
function Add-Run([string]$What, [hashtable]$World, [int]$N, [hashtable]$Run) {
    $key = "$What, $($World.Name)"
    if (-not $made.ContainsKey($key)) { $made[$key] = @{ Runs = 0; Times = New-Object Collections.Generic.List[double]; Wrong = New-Object Collections.Generic.List[string] } }
    $made[$key].Runs++
    if ($Run.Ended) { $made[$key].Times.Add($Run.Ended.Ms) }
    foreach ($why in $Run.Wrong) { $made[$key].Wrong.Add("run ${N}: $why") }
    if (-not $Run.Wrong.Count) { return $World }
    if ($Run.Ended) { [IO.File]::WriteAllText((Join-Path $at.out "failed-$($key -replace '[^a-z0-9.]+', '-')-$N.txt"), $Run.Ended.Said, $Plain) }
    # What went wrong stays as it is, and what comes next has a new world: ws refuses to go on with
    # what was cut short, and each of those refusals would be counted as another write gone wrong.
    return New-World $World.Name $World.Program
}

# --- the figures, and the control ----------------------------------------------------------------
function Get-Figures([double[]]$Values) {
    $sorted = [double[]]$Values.Clone()
    [Array]::Sort($sorted)
    $n = $sorted.Count
    $middle = ($sorted[[int][Math]::Floor(($n - 1) / 2)] + $sorted[[int][Math]::Floor($n / 2)]) / 2
    return @{ Median = $middle; P95 = $sorted[[int][Math]::Ceiling($n * 95 / 100) - 1]; Longest = $sorted[-1] }
}
$tried = Get-Figures ([double[]](100..1))
if ($tried.Median -ne 50.5 -or $tried.P95 -ne 95 -or (Get-Figures ([double[]](3, 1, 2))).Median -ne 2) { Stop-Here 'the figures are not worked out as they should be: nothing was started' }

# What each kind of write is, by its name in the report.
$kinds = [ordered]@{ 'open --cd' = ${function:Test-Open}; 'reconcile' = ${function:Test-Reconcile}; 'baseline put-back' = ${function:Test-PutBack} }

# A program that writes nothing and says 0 takes the place of ws for one write of each kind, right after eight
# that went well: what those left must not be taken for its own.
function Test-Control {
    $world = New-World 'control' $candidateProgram
    foreach ($kind in $kinds.Keys) {
        foreach ($n in 1..8) {
            $run = & $kinds[$kind] $world $n
            if ($run.Wrong.Count) { Stop-Here "control, ${kind}: a write of the candidate went wrong before the measurement began: $($run.Wrong -join '; ')" $(if ($run.Ended) { $run.Ended.Said }) }
        }
        $world.Program = $standInProgram
        $run = & $kinds[$kind] $world 9
        $world.Program = $candidateProgram
        if ($run.Ended.Status -ne 0) { Stop-Here "control, ${kind}: the program that writes nothing says $($run.Ended.Status) and not 0" }
        if (-not $run.Wrong.Count) { Stop-Here "control, ${kind}: that nothing was written was NOT NOTICED: this script cannot measure it" }
        Add-Line "control, ${kind}: a write that is skipped, with status 0, is noticed ($($run.Wrong[0]))"
    }
}

# --- the runs ------------------------------------------------------------------------------------
$mine = New-World 'candidate' $candidateProgram
$other = New-World 'released-0.3.0' $releasedProgram
Add-Line "----- report: $Runs writes of each kind -----"
foreach ($pair in @(@($mine, $CandidateSays), @($other, $Released.Says))) {
    $version = Start-Ws $pair[0] '--version'
    if ($version.Status -ne 0 -or $version.Said.Trim() -ne $pair[1]) { Stop-Here "$($pair[0].Name): ws --version: status $($version.Status), and it does not say that it is $($pair[1])" }
    Add-Line "$($pair[0].Name): $($pair[1])"
}
Add-Line "the candidate was built from: $CandidateBuilt"
Add-Line "Windows $([Environment]::OSVersion.Version), PowerShell $($PSVersionTable.PSVersion), $([Environment]::ProcessorCount) CPUs, $($drive.DriveFormat)"
Test-Control
# (In turn, so that what else the PC does meets both alike.)
foreach ($n in 1..$Runs) {
    $mine = Add-Run 'open --cd' $mine $n (Test-Open $mine $n)
    $other = Add-Run 'open --cd' $other $n (Test-Open $other $n)
    $mine = Add-Run 'reconcile' $mine $n (Test-Reconcile $mine $n)
    $other = Add-Run 'reconcile' $other $n (Test-Reconcile $other $n)
    $mine = Add-Run 'baseline put-back' $mine $n (Test-PutBack $mine $n)
}

function Format-Ms([double]$Value) { return $Value.ToString('0', $Invariant) }
# (What goes wrong is counted for each of the two by itself.)
$failed = [ordered]@{ 'candidate' = 0; 'released-0.3.0' = 0 }
foreach ($key in ($made.Keys | Sort-Object)) {
    $name = $key.Substring($key.LastIndexOf(', ') + 2)
    $wrongRuns = @($made[$key].Wrong | ForEach-Object { $_.Split(':')[0] } | Sort-Object -Unique).Count
    $failed[$name] += $wrongRuns
    $times = $made[$key].Times.ToArray()
    $line = "${key}: $($made[$key].Runs) runs, $wrongRuns wrong"
    if ($times.Count) {
        $is = Get-Figures $times
        $line += "; median $(Format-Ms $is.Median) ms, p95 $(Format-Ms $is.P95), longest $(Format-Ms $is.Longest); $(@($times | Where-Object { $_ -ge 1000 }).Count) of a second or more"
    }
    Add-Line $line
    foreach ($why in ($made[$key].Wrong | Select-Object -First 10)) { Add-Line "    $why" }
}
# What was kept or left: after writes that all went well there is none.
foreach ($name in @($failed.Keys)) {
    $left = @($worlds | Where-Object { $_.Name -eq $name } | ForEach-Object { Get-Everything $_.Top } | ForEach-Object { $_ } | Where-Object { $_ -is [IO.FileInfo] -and $_.Name -match '\.ws-tmp-' })
    Add-Line "${name}: $($left.Count) temporary or kept files left"
    $failed[$name] += $left.Count
}
foreach ($name in $failed.Keys) {
    if ($failed[$name]) { Add-Line "RESULT, ${name}: NOT ALL WELL ($($failed[$name])). The words of each run that went wrong are in out\failed-*.txt" }
    else { Add-Line "RESULT, ${name}: every write was what it was to be" }
}
if (-not $failed['candidate']) {
    Add-Line "(None wrong in $Runs of a kind. Were these runs independent of one another, that would say, with 95 % confidence: fewer than 3 in 100."
    Add-Line ' They are not known to be: they were made one after another, on one PC, and one decision of what protects it can hold for all'
    Add-Line ' of them. So this is what happened here, and no rate for other times or other PCs.)'
}
Add-Line '----- end of the report -----'
Save-Report
Show ''
Show "The report is $(Join-Path $at.out 'report.txt'). Nothing was removed: when it has been looked at, run this script with -Remove `"$root`""
if ($failed['candidate']) { exit 1 }
if ($failed['released-0.3.0']) { exit 2 }
exit 0
