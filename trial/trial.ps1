<#
trial.ps1: tries ws-0300-timing.ps1 on a GitHub-hosted Windows runner, with Windows PowerShell 5.1.
Never to be run anywhere else: it puts files into the profile and into C:\Program Files, and denies
rights on the Temp directory, on a machine that is thrown away afterwards.

  -Part run       the script as a person runs it, in a window with hostile variables; then its cleanup;
                  and what each variable controls
  -Part stops     what must stop it: other checksums, programs that cannot be started, that fail, or
                  that do not end
  -Part managed   managed settings of the machine: harmless, stopping the hooks, unreadable, broken
  -Part cleanup   what its cleanup must refuse, and what happens when it cannot finish

"The script itself" is the file as it is. "A changed copy" differs in what is named, and nothing else.
#>
param(
    [Parameter(Mandatory = $true)][string]$Script,
    [Parameter(Mandatory = $true)][ValidateSet('run', 'stops', 'managed', 'cleanup')][string]$Part
)
Set-StrictMode -Version 2.0
$ErrorActionPreference = 'Stop'
if ($env:GITHUB_ACTIONS -ne 'true' -or $env:RUNNER_ENVIRONMENT -ne 'github-hosted') { throw 'only on a GitHub-hosted runner' }
if ($PSVersionTable.PSEdition -ne 'Desktop' -or $PSVersionTable.PSVersion.Major -ne 5) { throw 'only with Windows PowerShell 5.1' }
[void][Reflection.Assembly]::LoadWithPartialName('System.IO.Compression')
[void][Reflection.Assembly]::LoadWithPartialName('System.IO.Compression.FileSystem')
$env:PSModulePath = Join-Path $PSHOME 'Modules'

$ps51 = Join-Path $env:SystemRoot 'System32\WindowsPowerShell\v1.0\powershell.exe'
$people = [IO.Path]::GetFullPath($env:USERPROFILE)
$temp = Join-Path $people 'AppData\Local\Temp'
$work = Join-Path $env:RUNNER_TEMP 'trial'
[void][IO.Directory]::CreateDirectory($work)
$Script = [IO.Path]::GetFullPath($Script)
$text = [IO.File]::ReadAllText($Script)
$sums = @{
    WsArchive = '3e37a8d6b45265270d879ab7a477d806f83aff3cc7638d8fb97f29cc73fe481f'; Ws = 'ba032b6a6a430b23335720431ec3d3abb93cde600ddcc92ba759f97abfbc3f99'
    TimerArchive = '3dec51acee1060908e67948838d6bc0a7aacde0774acebfa4afb220dcf0bc078'; Timer = 'e42ed192500a7191296b95d7b60d3a3466423535c7ba2b7d0e97ab389cfec5ca'
}
$script:failures = 0

# --- helpers -------------------------------------------------------------------------------------
# No path of the runner's in the log either.
function Hide([string]$Text) {
    foreach ($pair in @(@($work, '<trial>'), @($temp, '<Temp>'), @($people, '<profile>'), @($env:GITHUB_WORKSPACE, '<checkout>'), @($env:COMPUTERNAME, '<pc>'))) {
        if ($pair[0]) { $Text = $Text.Replace($pair[0], $pair[1]) }
    }
    return $Text
}
function Say([string]$Text) { [Console]::Out.WriteLine((Hide $Text)) }
function Check([bool]$Good, [string]$What) {
    if ($Good) { Say "PASS $What" } else { $script:failures++; Say "FAIL $What" }
}
function Get-Sum([string]$Path) { return (Get-FileHash -LiteralPath $Path -Algorithm SHA256).Hash.ToLowerInvariant() }
# powershell.exe -File, as a person starts it, in a window that has these variables too.
function Invoke-It([string]$Path, [string[]]$Words, [hashtable]$Hostile = @{}) {
    $was = @{}
    foreach ($name in $Hostile.Keys) { $was[$name] = [Environment]::GetEnvironmentVariable($name); [Environment]::SetEnvironmentVariable($name, $Hostile[$name]) }
    $ErrorActionPreference = 'Continue'
    try {
        $lines = @(& $ps51 -NoProfile -ExecutionPolicy Bypass -File $Path @Words 2>&1 | ForEach-Object { [string]$_ })
        $code = $LASTEXITCODE
    } finally { foreach ($name in $was.Keys) { [Environment]::SetEnvironmentVariable($name, $was[$name]) } }
    $root = ''
    foreach ($line in $lines) { if ($line -like 'working in *') { $root = $line.Substring(11) } }
    return @{ Exit = $code; Text = ($lines -join "`n"); Root = $root }
}
# Everything below a directory: name, attributes, size, last write and content.
function Get-Listing([string]$Top) {
    $prefix = $Top.TrimEnd('\').Length + 1
    return @(Get-ChildItem -LiteralPath $Top -Recurse -Force | ForEach-Object {
            $sum = '-'; $size = '-'; $time = '-'
            if (-not $_.PSIsContainer) { $sum = Get-Sum $_.FullName; $size = $_.Length; $time = $_.LastWriteTimeUtc.Ticks }
            '{0}|{1}|{2}|{3}' -f $_.FullName.Substring($prefix), $size, $time, $sum
        } | Sort-Object)
}
function Set-File([string]$Path, [string]$Text) { [void][IO.Directory]::CreateDirectory([IO.Path]::GetDirectoryName($Path)); [IO.File]::WriteAllText($Path, $Text) }
function New-Zip([string]$Name, [string]$Program, [string]$Entry) {
    $zip = Join-Path $work "$Name.zip"
    $archive = [IO.Compression.ZipFile]::Open($zip, [IO.Compression.ZipArchiveMode]::Create)
    try { [void][IO.Compression.ZipFileExtensions]::CreateEntryFromFile($archive, $Program, $Entry) } finally { $archive.Dispose() }
    return $zip
}
# A changed copy of the script: each of these texts is in it once, and is another one there.
function New-Copy([string]$Name, [string[]]$Pairs) {
    $changed = $text
    for ($n = 0; $n -lt $Pairs.Count; $n += 2) {
        if (($changed.Length - $changed.Replace($Pairs[$n], '').Length) -ne $Pairs[$n].Length) { throw "not in the script exactly once: $($Pairs[$n])" }
        $changed = $changed.Replace($Pairs[$n], $Pairs[$n + 1])
    }
    $path = Join-Path $work "$Name.ps1"
    [IO.File]::WriteAllText($path, $changed, (New-Object Text.ASCIIEncoding))
    return $path
}
# The two published archives, once for all of a part, held to the recorded sums.
function Get-Archives {
    [Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12
    $client = New-Object Net.WebClient
    $a = Join-Path $work 'ws.zip'; $b = Join-Path $work 'timer.zip'
    $client.DownloadFile('https://github.com/ArrushC/workstation/releases/download/ws-v0.3.0/ws-0.3.0-x86_64-pc-windows-msvc.zip', $a)
    $client.DownloadFile('https://github.com/sharkdp/hyperfine/releases/download/v2.0.0/hyperfine-v2.0.0-x86_64-pc-windows-msvc.zip', $b)
    $client.Dispose()
    if ((Get-Sum $a) -ne $sums.WsArchive -or (Get-Sum $b) -ne $sums.TimerArchive) { throw 'the archives are not the published ones' }
    return @('-WsArchive', $a, '-TimerArchive', $b)
}
# The same from a prompt without administrator's rights, as a person is to start it: runas gives a
# program such a token, of the same account. What it says and its exit code come back in files.
function Invoke-Ordinary([string[]]$Words) {
    $place = Join-Path $temp ('trial-ordinary-' + [Guid]::NewGuid().ToString('N').Substring(0, 8))
    [void][IO.Directory]::CreateDirectory($place)
    $quoted = @($Words | ForEach-Object { '"' + $_ + '"' }) -join ' '
    $lines = "@`"$ps51`" -NoProfile -ExecutionPolicy Bypass -File `"$Script`" $quoted >`"$place\said.txt`" 2>&1", "@>`"$place\code.txt`" echo %ERRORLEVEL%", "@ren `"$place\code.txt`" ended.txt"
    [IO.File]::WriteAllLines("$place\start.cmd", $lines, (New-Object Text.ASCIIEncoding))
    & runas.exe /trustlevel:0x20000 /machine:amd64 "cmd.exe /d /c $place\start.cmd" | Out-Null
    for ($n = 0; $n -lt 480 -and -not (Test-Path -LiteralPath "$place\ended.txt"); $n++) { Start-Sleep -Milliseconds 250 }
    if (-not (Test-Path -LiteralPath "$place\ended.txt")) { return @{ Exit = -1; Text = 'it did not start, or did not end within two minutes'; Root = '' } }
    $said = [IO.File]::ReadAllText("$place\said.txt") -replace "`r", ''
    $root = ''
    foreach ($line in ($said -split "`n")) { if ($line -like 'working in *') { $root = $line.Substring(11) } }
    return @{ Exit = [int][IO.File]::ReadAllText("$place\ended.txt").Trim(); Text = $said; Root = $root }
}
function Get-StopLine([string]$Text) { return (($Text -split "`n") | Where-Object { $_ -match '^(STOP|KEPT|left)' } | Select-Object -First 1) }
function Remove-Made([hashtable]$Of, [string]$What, [hashtable]$Hostile = @{}) {
    $gone = Invoke-It $Script @('-Remove', $Of.Root) $Hostile
    Check ($gone.Exit -eq 0 -and -not (Test-Path -LiteralPath $Of.Root)) "${What}: the script's own cleanup removes what is there"
}
# Stand-ins for ws, which write down the environment that they were given. $Mode: none, first (the
# merge fails), some (every tenth timed run fails), hangs (the first timed run does not end), warmup
# and warmup-version (one run that is not counted fails, of claude-settings or of --version).
function New-StandIn([string]$Mode) {
    $source = @'
using System; using System.IO; using System.Collections; using System.Text; using System.Threading;
static class StandIn {
    static int Main(string[] words) {
        string mode = "@MODE@";
        string timed = Environment.GetEnvironmentVariable("HYPERFINE_ITERATION");
        var all = new StringBuilder("-- " + (timed == null ? "by the script" : "by the timer") + "\r\n");
        foreach (DictionaryEntry one in Environment.GetEnvironmentVariables()) all.Append(one.Key + "=" + one.Value + "\r\n");
        File.AppendAllText(Path.Combine(AppDomain.CurrentDomain.BaseDirectory, "environment.txt"), all.ToString());
        if (mode == "warmup" && timed == "warmup-3" && words[0] == "claude-settings") return 7;
        if (mode == "warmup-version" && timed == "warmup-0" && words[0] == "--version") return 7;
        if (words.Length == 1 && words[0] == "--version") { Console.WriteLine("ws 0.3.0 (e5c6648b3902)"); return 0; }
        if (mode == "first") return 1;
        string own = Path.Combine(Environment.GetEnvironmentVariable("WS_STATE_DIR"), "claude-settings");
        if (!Directory.Exists(own)) { Directory.CreateDirectory(Path.Combine(own, "copies")); File.WriteAllText(Path.Combine(own, "permissions.json"), "{}"); File.WriteAllText(Path.Combine(own, "copies", "first.json"), "{}"); }
        int number;
        if (timed != null && int.TryParse(timed, out number)) {
            if (mode == "some" && number % 10 == 0) return 1;
            if (mode == "hangs") Thread.Sleep(100000);
        }
        return 0;
    }
}
'@
    $program = Join-Path $work "stand-in-$Mode.exe"
    Add-Type -TypeDefinition $source.Replace('@MODE@', $Mode) -OutputAssembly $program -OutputType ConsoleApplication
    $zip = New-Zip "stand-in-$Mode" $program 'ws.exe'
    return @{ Zip = $zip; Pairs = @($sums.WsArchive, (Get-Sum $zip), $sums.Ws, (Get-Sum $program)) }
}

# A stand-in for the timer: its 100 "times" are 1 to 100 ms, in no order, and twice that for --version.
function New-KnownTimer {
    $source = @'
using System; using System.Globalization; using System.IO; using System.Text;
static class KnownTimer {
    static int Main(string[] words) {
        var all = new StringBuilder("{\"results\":[");
        for (int command = 1; command <= 2; command++) {
            all.Append(command == 1 ? "{\"measurements\":[" : ",{\"measurements\":[");
            for (int n = 1; n <= 100; n++) {
                string seconds = (command * ((n * 37) % 101) / 1000.0).ToString("R", CultureInfo.InvariantCulture);
                all.Append((n == 1 ? "" : ",") + "{\"time_wall_clock\":{\"value\":" + seconds + "},\"time_cpu\":{\"value\":" + seconds + "},\"exit_code\":0}");
            }
            all.Append("]}");
        }
        File.WriteAllText(words[Array.IndexOf(words, "--export-json") + 1], all.Append("]}").ToString());
        return 0;
    }
}
'@
    $program = Join-Path $work 'known-timer.exe'
    Add-Type -TypeDefinition $source -OutputAssembly $program -OutputType ConsoleApplication
    $zip = New-Zip 'known-timer' $program 'hyperfine-v2.0.0-x86_64-pc-windows-msvc/hyperfine.exe'
    return @{ Zip = $zip; Pairs = @($sums.TimerArchive, (Get-Sum $zip), $sums.Timer, (Get-Sum $program)) }
}

Say "Windows PowerShell $($PSVersionTable.PSVersion), $($PSVersionTable.PSEdition); part: $Part"
Say "ws-0300-timing.ps1: sha256 $(Get-Sum $Script), $((Get-Item -LiteralPath $Script).Length) bytes"

# Places that count as real, in this machine's profile: nothing may touch them.
$real = @('.claude\settings.json', '.config\mise\config.toml', '.config\workstation\projects.toml', '.local\state\workstation\baseline.json',
    'AppData\Local\workstation\baseline.json', 'AppData\Local\workstation\claude-settings\permissions.json')
foreach ($one in $real) { Set-File (Join-Path $people $one) "real: $one" }
function Get-Real { return @($real | ForEach-Object { $path = Join-Path $people $_; '{0}|{1}|{2}' -f $_, (Get-Item -LiteralPath $path).LastWriteTimeUtc.Ticks, (Get-Sum $path) }) + @(Get-ChildItem -LiteralPath (Join-Path $people 'AppData\Local\workstation'), (Join-Path $people '.claude') -Recurse -Force | ForEach-Object FullName) }
$realBefore = Get-Real
$tempBefore = @(Get-ChildItem -LiteralPath $temp -Force | ForEach-Object Name)

switch ($Part) {
    'run' {
        # Every variable that ws, the timer or this script could go by leads to a decoy of its own.
        $decoys = Join-Path $work 'decoys'
        $hostile = @{ CLAUDE_CODE_SAFE_MODE = '1'; CLAUDE_CODE_SIMPLE = '1' }
        foreach ($name in 'HOME', 'USERPROFILE', 'LOCALAPPDATA', 'APPDATA', 'TEMP', 'TMP', 'TMPDIR', 'WS_REPO', 'WS_STATE_DIR', 'WS_CONFIG_DIR',
            'XDG_STATE_HOME', 'XDG_CONFIG_HOME', 'XDG_DATA_HOME', 'XDG_CACHE_HOME', 'CLAUDE_CONFIG_DIR', 'MISE_CONFIG_DIR', 'MISE_DATA_DIR') {
            $hostile[$name] = Join-Path $decoys $name
            if ($name -eq 'USERPROFILE') { foreach ($file in 'Local\Temp\keep.txt', 'Local\keep.txt', 'Roaming\keep.txt') { Set-File (Join-Path $hostile[$name] "AppData\$file") "decoy: $file" } }
            foreach ($file in 'config.toml', 'settings.json', '.claude\settings.json', 'workstation\baseline.json', 'claude-settings\permissions.json') { Set-File (Join-Path $hostile[$name] $file) "decoy: $name $file" }
        }
        # (Modules under the names of PowerShell's own, which leave a file behind if one is loaded.)
        $hostile.PSModulePath = Join-Path $decoys 'modules'
        foreach ($name in 'Microsoft.PowerShell.Management', 'Microsoft.PowerShell.Utility', 'Microsoft.PowerShell.Security') { Set-File (Join-Path $hostile.PSModulePath "$name\$name.psm1") "[IO.File]::WriteAllText('$decoys\loaded-$name.txt', 'x')" }
        $trap = Join-Path $hostile.USERPROFILE 'AppData\Local\Temp\ws-0300-timing-0123abcd'
        Set-File (Join-Path $trap 'made-by-ws-0300-timing.txt') 'x'; Set-File (Join-Path $trap 'keep.txt') 'x'
        $before = Get-Listing $decoys
        $ran = Invoke-It $Script @() $hostile
        Say "===== what the script shows, in a window with $($hostile.Count) hostile variables ====="
        Say $ran.Text
        Say '====='
        Check ($ran.Exit -eq 0) 'the script itself ends with 0'
        if (-not $ran.Root) { exit 1 }
        Check ($ran.Text -match 'claude-settings: mean .*100 runs, statuses 0x100;' -and $ran.Text -match '--version: mean .*100 runs, statuses 0x100') '100 runs of each command, all with 0'
        Check ($ran.Text -match 'nothing written, renamed or touched: \d+ entries') 'nothing written in the timed runs'
        Check ([IO.Path]::GetDirectoryName($ran.Root) -eq $temp) 'it worked in the Temp directory that Windows names, not where the variables lead'
        foreach ($pair in @(@('get\ws-0.3.0-x86_64-pc-windows-msvc.zip', 'WsArchive'), @('bin\ws.exe', 'Ws'), @('get\hyperfine-v2.0.0-x86_64-pc-windows-msvc.zip', 'TimerArchive'), @('bin\hyperfine.exe', 'Timer'))) {
            $sum = Get-Sum (Join-Path $ran.Root $pair[0])
            Check ($sum -eq $sums[$pair[1]]) "$($pair[0]) is the recorded one: $sum"
        }
        $led = Invoke-It $Script @('-Remove', $trap) $hostile
        Check ($led.Exit -eq 3 -and $led.Text -match 'KEPT, nothing was removed: it is not directly in') "its cleanup, in the same window, given a directory with the right name and note where USERPROFILE leads: $(Get-StopLine $led.Text)"
        $results = @(([IO.File]::ReadAllText((Join-Path $ran.Root 'out\times.json')) | ConvertFrom-Json).results)
        for ($n = 0; $n -lt 2; $n++) {
            $sorted = @($results[$n].measurements | ForEach-Object { 1000 * [double]$_.time_wall_clock.value } | Sort-Object)
            $say = { param($Value) ([double]$Value).ToString('0.00', [Globalization.CultureInfo]::InvariantCulture) }
            $want = "median $(& $say (($sorted[49] + $sorted[50]) / 2)), sd [0-9.]+, p95 $(& $say $sorted[94]), min $(& $say $sorted[0]), max $(& $say $sorted[99]),"
            Check ($sorted.Count -eq 100 -and $ran.Text -match (('claude-settings', '--version')[$n] + ': mean [0-9.]+ ms, ' + $want)) "$(('claude-settings', '--version')[$n]): the figures are those worked out here from the 100 times: $want"
        }
        Check ($ran.Text -match '(?m)^extrapolated, not measured: ' -and $ran.Text -notmatch '(?m)^two runs') 'twice the mean is called an extrapolation'
        $after = Get-Listing $decoys
        $changed = @(Compare-Object $before $after)
        # (PowerShell and .NET keep files of their own where LOCALAPPDATA or APPDATA leads, for any script.)
        $others = @($changed | Where-Object { $_.SideIndicator -eq '<=' -or $_.InputObject -notmatch '^(LOCALAPPDATA|APPDATA|USERPROFILE\\AppData\\(Local|Roaming))(\\Microsoft(\\|\|)|\|)' })
        foreach ($one in $changed) { Say "  in the decoys: $($one.SideIndicator) $(($one.InputObject -split '\|')[0])" }
        Check ($others.Count -eq 0) "the $($before.Count) entries of the decoys are as they were ($($changed.Count) new ones are PowerShell's own)"
        $report = [IO.File]::ReadAllText((Join-Path $ran.Root 'out\report.txt'))
        Check (-not $report.Contains($people) -and -not $report.Contains($env:USERNAME) -and -not $report.Contains($env:COMPUTERNAME)) 'the report has no path, account or name of the machine in it'
        foreach ($empty in 'temp', 'xdg', 'local', 'roaming', 'none', 'run') { Check (@(Get-ChildItem -LiteralPath (Join-Path $ran.Root $empty) -Force).Count -eq 0) "nothing was put into its own '$empty'" }

        # What each variable controls, shown with the released ws itself.
        $ws = Join-Path $work 'ws.exe'
        [IO.File]::Copy((Join-Path $ran.Root 'bin\ws.exe'), $ws)
        function Test-Control([string]$Name, [string[]]$Without, [string]$Expected, [int]$Status, [string]$In = $temp) {
            $base = Join-Path $In "trial-control-$Name"
            foreach ($one in 'state', 'local', 'xdg', 'temp', 'config') { [void][IO.Directory]::CreateDirectory((Join-Path $base $one)) }
            Copy-Item -LiteralPath (Join-Path $ran.Root 'repo') -Destination (Join-Path $base 'repo') -Recurse
            foreach ($one in 'dangerous-command-guard.sh', 'secret-guard.sh') { Set-File (Join-Path $base "home\.claude\hooks\$one") '#' }
            Set-File (Join-Path $base 'home\.claude\notify.sh') '#'
            Set-File (Join-Path $base 'home\.claude\settings.json') '{"model":"made-up"}'
            Copy-Item -LiteralPath (Join-Path $ran.Root 'repo') -Destination (Join-Path $base 'home\.config-mise') -Recurse
            [void][IO.Directory]::CreateDirectory((Join-Path $base 'home\.config'))
            [IO.Directory]::Move((Join-Path $base 'home\.config-mise'), (Join-Path $base 'home\.config\mise'))
            $start = New-Object Diagnostics.ProcessStartInfo $ws, 'claude-settings'
            $start.UseShellExecute = $false; $start.CreateNoWindow = $true; $start.RedirectStandardOutput = $true; $start.RedirectStandardError = $true
            $start.EnvironmentVariables.Clear()
            $set = @{ SystemRoot = $env:SystemRoot; USERPROFILE = "$base\home"; HOME = "$base\elsewhere"; LOCALAPPDATA = "$base\local"; XDG_STATE_HOME = "$base\xdg"; TEMP = "$base\temp"; TMP = "$base\temp"; WS_REPO = "$base\repo"; WS_STATE_DIR = "$base\state"; WS_CONFIG_DIR = "$base\config" }
            foreach ($one in $set.Keys) { if ($Without -notcontains $one) { $start.EnvironmentVariables.Add($one, $set[$one]) } }
            $process = [Diagnostics.Process]::Start($start)
            $words = $process.StandardOutput.ReadToEndAsync(); $errors = $process.StandardError.ReadToEndAsync()
            $process.WaitForExit()
            $records = @(Get-ChildItem -LiteralPath $base -Recurse -Force -Filter 'permissions.json' | ForEach-Object { $_.FullName.Substring($base.Length + 1) })
            $left = @('xdg', 'temp', 'config' | Where-Object { @(Get-ChildItem -LiteralPath (Join-Path $base $_) -Force).Count })
            $merged = [IO.File]::ReadAllText((Join-Path $base 'home\.claude\settings.json')).Contains('PreToolUse')
            $said = ($words.Result + $errors.Result).Trim().Replace($base, '<base>')
            if ($In -ne $temp) {
                # (An observation, and no check: the script works in the profile, and never here.)
                $creators = @((Get-Acl -LiteralPath "$base\home\.claude").Access | Where-Object { [string]$_.IdentityReference -eq 'CREATOR OWNER' }).Count
                Say "  observed on the drive $($In.Substring(0, 2)), whose lists of permissions have $creators entries for CREATOR OWNER: status $($process.ExitCode), settings merged: $merged"
                Say "  it said: $said"
                return
            }
            Check ($process.ExitCode -eq $Status -and $merged -eq ($Status -eq 0) -and ($records -join ' ') -eq $Expected -and -not $left.Count -and -not (Test-Path -LiteralPath "$base\elsewhere")) "without '$($Without -join ', ')': status $($process.ExitCode), settings of USERPROFILE merged: $merged, the record is at '$($records -join ' ')'; nothing in XDG_STATE_HOME, TEMP, WS_CONFIG_DIR or HOME"
            if ($process.ExitCode) { Say "  it said: $said" }
        }
        Test-Control 'all' @() 'state\claude-settings\permissions.json' 0
        Test-Control 'state' @('WS_STATE_DIR') 'local\workstation\claude-settings\permissions.json' 0
        Test-Control 'local' @('WS_STATE_DIR', 'LOCALAPPDATA') 'home\AppData\Local\workstation\claude-settings\permissions.json' 0
        Test-Control 'repo' @('WS_REPO') 'state\claude-settings\permissions.json' 0
        Test-Control 'home' @('USERPROFILE') '' 1
        Test-Control 'other-drive' @() '' 0 $work

        # From an ordinary prompt: the run, and its cleanup.
        $plain = Invoke-Ordinary @()
        Check ($plain.Exit -eq 0 -and $plain.Text -match 'administrator: False' -and $plain.Text -match 'claude-settings: mean .*statuses 0x100') "the script itself, from a prompt without administrator's rights: exit $($plain.Exit): $(($plain.Text -split "`n") | Where-Object { $_ -match '^(Windows |claude-settings: mean|STOP|it did not)' })"
        if ($plain.Root) {
            $gone = Invoke-Ordinary @('-Remove', $plain.Root)
            Check ($gone.Exit -eq 0 -and -not (Test-Path -LiteralPath $plain.Root)) "and its cleanup, from the same prompt: exit $($gone.Exit)"
        }

        # What the script gives to what it starts, written down by a stand-in in ws's place.
        $archives = @('-TimerArchive', (Join-Path $ran.Root 'get\hyperfine-v2.0.0-x86_64-pc-windows-msvc.zip'))
        $standIn = New-StandIn 'none'
        $copy = New-Copy 'probe' $standIn.Pairs
        $probe = Invoke-It $copy (@('-WsArchive', $standIn.Zip) + $archives) $hostile
        Check ($probe.Exit -eq 0) 'a changed copy (another ws, which writes its environment down) ends with 0'
        $seen = [IO.File]::ReadAllText((Join-Path $probe.Root 'bin\environment.txt'))
        $starts = @($seen -split '(?m)^-- ' | Where-Object { $_ })
        $fixed = 'WS_NONINTERACTIVE', 'SystemRoot', 'windir', 'SystemDrive'
        $wrong = New-Object Collections.Generic.List[string]
        foreach ($one in $starts) {
            foreach ($line in @($one -split "`r`n" | Select-Object -Skip 1 | Where-Object { $_ })) {
                $name, $value = $line -split '=', 2
                if ($name -like 'HYPERFINE_*' -or $fixed -contains $name) { if ($value -match 'decoys|\\Users\\') { $wrong.Add($line) } }
                elseif (-not $value.StartsWith($probe.Root + '\')) { $wrong.Add($line) }
            }
        }
        Check ($starts.Count -eq 213 -and $wrong.Count -eq 0) "$($starts.Count) starts (3 by the script, 210 by the timer): every variable leads into the new directory, or is one of $($fixed -join ', ') and the timer's own; wrong: $($wrong.Count)"
        foreach ($line in $wrong | Select-Object -First 5) { Say "  wrong: $line" }
        Say "  one start by the script had: $((@($starts[1] -split "`r`n" | Select-Object -Skip 1 | Where-Object { $_ } | Sort-Object) -join '; ').Replace($probe.Root, '<new>'))"
        Say "  one start by the timer had besides: $((@($starts[-1] -split "`r`n" | Where-Object { $_ -like 'HYPERFINE_*' } | Sort-Object) -join '; '))"
        Remove-Made $probe 'the changed copy'
        Remove-Made $ran 'the script itself, in the window with the hostile variables' $hostile
    }
    'stops' {
        # Where it cannot work at all.
        $lines = @(& pwsh.exe -NoProfile -File $Script 2>&1 | ForEach-Object { [string]$_ })
        Check ($LASTEXITCODE -eq 3 -and $lines.Count -eq 1 -and $lines[0] -match 'STOP: this script is for Windows PowerShell 5.1') "started with PowerShell 7: exit ${LASTEXITCODE}: $lines"
        [Environment]::SetEnvironmentVariable('__PSLockdownPolicy', '4', 'Machine')
        try { $held = Invoke-It $Script @() } finally { [Environment]::SetEnvironmentVariable('__PSLockdownPolicy', $null, 'Machine') }
        Check ($held.Exit -eq 3 -and $held.Text -match 'STOP: PowerShell is held to its constrained mode' -and -not $held.Root) "where PowerShell is held to its constrained mode: exit $($held.Exit): $(Get-StopLine $held.Text)"

        $archives = Get-Archives
        $other = Invoke-It $Script @('-WsArchive', $archives[3], '-TimerArchive', $archives[3])
        Check ($other.Exit -eq 3 -and $other.Text -match 'STOP: the archive of ws.exe is not the published one' -and @(Get-ChildItem -LiteralPath (Join-Path $other.Root 'bin')).Count -eq 0) "the script itself, given another archive: exit $($other.Exit), nothing unpacked: $(Get-StopLine $other.Text)"
        Remove-Made $other 'another archive'
        $second = Invoke-It $Script @('-WsArchive', $archives[1], '-TimerArchive', $archives[1])
        Check ($second.Exit -eq 3 -and $second.Text -match 'STOP: the archive of hyperfine.exe is not the published one' -and $second.Text -notmatch 'first merge') "the script itself, given another timer: exit $($second.Exit): $(Get-StopLine $second.Text)"
        Remove-Made $second 'another timer'
        $gone = Invoke-It $Script @('-WsArchive', (Join-Path $work 'no-such.zip'), '-TimerArchive', $archives[3])
        Check ($gone.Exit -eq 3 -and $gone.Text -match 'STOP: the archive of ws.exe could not be had') "the script itself, given a file that is not there: exit $($gone.Exit)"
        Remove-Made $gone 'no archive'
        $copy = New-Copy 'program' @($sums.Ws, ('0' * 64))
        $program = Invoke-It $copy $archives
        Check ($program.Exit -eq 3 -and $program.Text -match 'STOP: ws.exe is not the published one: it was not started' -and $program.Text -notmatch 'first merge') "a changed copy (another sum for ws.exe): exit $($program.Exit): $(Get-StopLine $program.Text)"
        Remove-Made $program 'another program'
        $copy = New-Copy 'layer' @('"effortLevel": "xhigh"', '"effortLevel": "high"')
        $layer = Invoke-It $copy $archives
        Check ($layer.Exit -eq 3 -and $layer.Text -match "STOP: settings.seed.json in this script is not the repository's") "a changed copy (one word of the settings in it): exit $($layer.Exit)"
        Remove-Made $layer 'another layer'

        # A machine that refuses to start what is in the Temp directory.
        & icacls.exe $temp /deny '*S-1-1-0:(OI)(IO)(X)' | Out-Null
        try { $refused = Invoke-It $Script $archives } finally { & icacls.exe $temp /remove:d '*S-1-1-0' | Out-Null }
        Check ($refused.Exit -eq 3 -and $refused.Text -match 'STOP: ws.exe could not be started' -and $refused.Text -notmatch 'mean') "the script itself, where nothing in Temp may be started: exit $($refused.Exit): $(Get-StopLine $refused.Text)"
        Remove-Made $refused 'a refused start'

        $standIn = New-StandIn 'first'
        $fails = Invoke-It (New-Copy 'first' $standIn.Pairs) @('-WsArchive', $standIn.Zip, '-TimerArchive', $archives[3])
        Check ($fails.Exit -eq 3 -and $fails.Text -match 'STOP: the first merge ended with 1: nothing is timed' -and $fails.Text -notmatch 'mean|timer:') "a changed copy (a ws whose merge fails): exit $($fails.Exit): $(Get-StopLine $fails.Text)"
        Remove-Made $fails 'a merge that fails'
        $standIn = New-StandIn 'some'
        $some = Invoke-It (New-Copy 'some' $standIn.Pairs) @('-WsArchive', $standIn.Zip, '-TimerArchive', $archives[3])
        Check ($some.Exit -eq 3 -and $some.Text -match 'STOP: (claude-settings: \d+ of 100 runs failed|the timer ended at a run that failed: claude-settings, non-zero exit code 1 in the first benchmark run)' -and $some.Text -notmatch 'mean') "a changed copy (a ws that fails now and then): exit $($some.Exit): $(Get-StopLine $some.Text)"
        Remove-Made $some 'runs that fail'
        # A run that is not counted, and fails.
        foreach ($case in @(@('warmup', 'claude-settings', 'warmup iteration 3'), @('warmup-version', '--version', 'the first warmup run'))) {
            $standIn = New-StandIn $case[0]
            $given = @('-WsArchive', $standIn.Zip, '-TimerArchive', $archives[3])
            $warm = Invoke-It (New-Copy $case[0] $standIn.Pairs) $given
            Check ($warm.Exit -eq 3 -and $warm.Text -match "STOP: the timer ended at a run that failed: $($case[1]), non-zero exit code 7 in $($case[2])" -and $warm.Text -notmatch 'mean') "a changed copy (a ws of which one warmup run of $($case[1]) fails): exit $($warm.Exit): $(Get-StopLine $warm.Text)$(($warm.Text -split "`n") | Where-Object { $_ -like 'claude-settings: mean*' })"
            Remove-Made $warm 'a warmup run that fails'
            if ($case[0] -eq 'warmup' -and -not $text.Contains('--runs {1} --ignore-failure')) {
                $told = Invoke-It (New-Copy 'warmup-ignored' ($standIn.Pairs + @('--runs {1} ', '--runs {1} --ignore-failure '))) $given
                Check ($told.Exit -eq 0 -and $told.Text -match 'claude-settings: mean .*statuses 0x100') "control: told to ignore failures, the timer hides that warmup run, and there are figures: exit $($told.Exit)"
                Remove-Made $told 'the control'
            }
        }
        # Figures that are known beforehand: 1 to 100 ms.
        $timer = New-KnownTimer
        $known = Invoke-It (New-Copy 'known' $timer.Pairs) @('-WsArchive', $archives[1], '-TimerArchive', $timer.Zip)
        $line = ($known.Text -split "`n") | Where-Object { $_ -like 'claude-settings: mean*' }
        Check ($known.Exit -eq 0 -and $line -match 'mean 50\.50 ms, median 50\.50, sd 28\.87, p95 95\.00, min 1\.00, max 100\.00,.* 41 not under 60 ms') "a changed copy (a timer whose times are 1 to 100 ms): $line"
        Remove-Made $known 'known times'
        $standIn = New-StandIn 'hangs'
        $hangs = Invoke-It (New-Copy 'hangs' ($standIn.Pairs + @('$timerWords 240', '$timerWords 6'))) @('-WsArchive', $standIn.Zip, '-TimerArchive', $archives[3])
        $left = @(Get-Process | Where-Object { try { $_.MainModule.FileName.StartsWith($hangs.Root, [StringComparison]::OrdinalIgnoreCase) } catch { $false } })
        Check ($hangs.Exit -eq 3 -and $hangs.Text -match 'STOP: hyperfine.exe had not ended after 6 seconds, and was ended' -and $left.Count -eq 0) "a changed copy (a ws that does not end; 6 s instead of 240): exit $($hangs.Exit), $($left.Count) of its programs left: $(Get-StopLine $hangs.Text)"
        Remove-Made $hangs 'a run that does not end'
    }
    'managed' {
        $archives = Get-Archives
        $directory = 'C:\Program Files\ClaudeCode'
        $file = Join-Path $directory 'managed-settings.json'
        $more = Join-Path $directory 'managed-settings.d'
        if (Test-Path -LiteralPath $directory) { throw 'this machine has managed settings already' }
        function Test-Managed([string]$What, [string]$In, [string]$Text, [bool]$Figures, [string]$Deny) {
            Set-File $In $Text
            $denied = $true
            if ($Deny) {
                & icacls.exe $Deny /deny '*S-1-1-0:(RD)' | Out-Null
                try { if ($Deny -eq $In) { [void][IO.File]::ReadAllText($In) } else { [void][IO.Directory]::GetFiles($Deny) }; $denied = $false } catch { Say "  (it may not be read: $($_.Exception.InnerException.GetType().Name))" }
            }
            Check $denied "${What}: they are as this says"
            try { $ran = Invoke-It $Script $archives } finally {
                if ($Deny) { & icacls.exe $Deny /remove:d '*S-1-1-0' | Out-Null }
                [IO.Directory]::Delete($directory, $true)
            }
            $said = ($ran.Text -split "`n") | Where-Object { $_ -match '^(STOP|claude-settings:)' } | Select-Object -First 1
            if ($Figures) { Check ($ran.Exit -eq 0 -and $ran.Text -match 'claude-settings: mean .*statuses 0x100') "${What}: exit $($ran.Exit): $said" }
            else {
                $timed = Test-Path -LiteralPath (Join-Path $ran.Root 'out\times.json')
                Check ($ran.Exit -eq 3 -and $ran.Text -match 'STOP: the first merge ended with 3' -and $ran.Text -notmatch 'mean|timer:' -and -not $timed) "${What}: exit $($ran.Exit), nothing timed: $said"
            }
            $found = @(Get-ChildItem -LiteralPath $ran.Root -Recurse -Force -File | Where-Object { $_.Extension -in '.txt', '.json', '.lock' -and [IO.File]::ReadAllText($_.FullName).Contains('SECRET') })
            Check (-not $ran.Text.Contains('SECRET') -and $found.Count -eq 0) "${What}: nothing of what is in them is shown, or in a file of the run"
            Say "  the report says: $(($ran.Text -split "`n") | Where-Object { $_ -match 'managed settings: (seen|not seen)' } | ForEach-Object { $_ -replace '.*(a directory of managed settings: (not )?seen).*', '$1' })"
            Remove-Made $ran $What
        }
        Test-Managed 'harmless managed settings' $file '{"env":{"SOME":"SECRET"}}' $true ''
        Test-Managed 'managed settings that turn the hooks off' $file '{"disableAllHooks":true,"env":{"SOME":"SECRET"}}' $false ''
        Test-Managed 'managed settings that may not be read' $file '{"env":{"SOME":"SECRET"}}' $false $file
        Test-Managed 'managed settings that are no JSON' $file 'SECRET{' $false ''
        Test-Managed 'a directory managed-settings.d that may not be read' (Join-Path $more 'one.json') '{"env":{"SOME":"SECRET"}}' $false $more
        Check (-not (Test-Path -LiteralPath $directory)) 'the directory of the trial is gone again'
    }
    'cleanup' {
        $archives = Get-Archives
        $outside = Join-Path $work 'outside'
        foreach ($one in 'keep.txt', 'home\.claude\settings.json', '.claude\settings.json', '.claude\notify.sh', '.claude\hooks\secret-guard.sh') { Set-File (Join-Path $outside $one) "outside: $one" }
        $outsideBefore = Get-Listing $outside
        function Test-Kept([string]$What, [string]$Path, [string]$Why, [string]$Copy = $Script) {
            $listed = @(Get-Listing $Path)
            $ran = Invoke-It $Copy @('-Remove', $Path)
            $same = @(Compare-Object $listed (Get-Listing $Path)).Count -eq 0
            Check ($ran.Exit -eq 3 -and $ran.Text -match "KEPT, nothing was removed: .*$Why" -and $same) "${What}: exit $($ran.Exit), all $($listed.Count) entries still there: $(Get-StopLine $ran.Text)"
        }
        $note = 'made-by-ws-0300-timing.txt'
        Test-Kept 'a directory somewhere else' $outside 'not directly in the directory'
        $named = Join-Path $work 'ws-0300-timing-0123abcd'; Set-File (Join-Path $named $note) 'x'; Set-File (Join-Path $named 'keep.txt') 'x'
        Test-Kept 'one somewhere else with the right name and note' $named 'not directly in the directory'
        $stranger = Join-Path $temp 'somebody-elses'; Set-File (Join-Path $stranger $note) 'x'; Set-File (Join-Path $stranger 'keep.txt') 'x'
        Test-Kept 'another directory in Temp, even with the note' $stranger 'its name is not one'
        $noNote = Join-Path $temp 'ws-0300-timing-0123abcd'; Set-File (Join-Path $noNote 'keep.txt') 'x'
        Test-Kept 'one with the right name and no note' $noNote 'the note that this script leaves'
        $all = Invoke-It $Script @('-Remove', $temp); Check ($all.Exit -eq 3 -and $all.Text -match 'KEPT, nothing was removed: it is not directly in' -and (Test-Path -LiteralPath (Join-Path $stranger 'keep.txt'))) "the Temp directory itself: $(Get-StopLine $all.Text)"
        $up = Invoke-It $Script @('-Remove', "$noNote\..\somebody-elses"); Check ($up.Exit -eq 3 -and (Test-Path -LiteralPath (Join-Path $stranger 'keep.txt'))) "a path that goes up and down again: $(Get-StopLine $up.Text)"

        # A junction in the place of a directory of the script's own.
        Set-File (Join-Path $outside $note) 'x'; $outsideBefore = Get-Listing $outside
        $junction = Join-Path $temp 'ws-0300-timing-aaaa0000'
        [void](New-Item -ItemType Junction -Path $junction -Value $outside)
        $ran = Invoke-It $Script @('-Remove', $junction)
        Check ($ran.Exit -eq 3 -and $ran.Text -match 'KEPT, nothing was removed: a link, which is not followed' -and (Test-Path -LiteralPath $junction)) "a junction with the right name, to a directory with the note: $(Get-StopLine $ran.Text)"
        [IO.Directory]::Delete($junction)
        Check (@(Compare-Object $outsideBefore (Get-Listing $outside)).Count -eq 0) 'what the junction leads to is as it was'

        # Links in a directory that the script made.
        $made = Invoke-It $Script $archives
        Check ($made.Exit -eq 0) 'the script itself has run, and left its directory'
        $inner = Join-Path $made.Root 'home\.claude\hooks\link'
        [void](New-Item -ItemType Junction -Path $inner -Value $outside)
        $ran = Invoke-It $Script @('-Remove', $made.Root)
        Check ($ran.Exit -eq 3 -and $ran.Text -match 'KEPT, nothing was removed: a link, which is not followed' -and (Test-Path -LiteralPath (Join-Path $made.Root 'bin\ws.exe'))) "a junction deep inside: $(Get-StopLine $ran.Text)"
        [IO.Directory]::Delete($inner)
        [void](New-Item -ItemType SymbolicLink -Path $inner -Value (Join-Path $outside 'keep.txt'))
        $ran = Invoke-It $Script @('-Remove', $made.Root)
        Check ($ran.Exit -eq 3 -and $ran.Text -match 'KEPT, nothing was removed: a link, which is not followed' -and (Test-Path -LiteralPath (Join-Path $made.Root 'bin\ws.exe'))) "a symbolic link to a file inside: $(Get-StopLine $ran.Text)"
        [IO.File]::Delete($inner)
        Check (@(Compare-Object $outsideBefore (Get-Listing $outside)).Count -eq 0) 'what the links lead to is as it was'

        # A program of it that still runs.
        $busy = Join-Path $made.Root 'bin\busy.exe'
        $sleeper = Join-Path $work 'sleeper.exe'
        Add-Type -TypeDefinition 'static class Sleeper { static void Main() { System.Threading.Thread.Sleep(120000); } }' -OutputAssembly $sleeper -OutputType ConsoleApplication
        [IO.File]::Copy($sleeper, $busy)
        $process = Start-Process -FilePath $busy -PassThru -WindowStyle Hidden
        $ran = Invoke-It $Script @('-Remove', $made.Root)
        Check ($ran.Exit -eq 3 -and $ran.Text -match 'still running' -and (Test-Path -LiteralPath (Join-Path $made.Root 'bin\ws.exe'))) "a program in it that runs: $(Get-StopLine $ran.Text)"
        $process.Kill(); $process.WaitForExit(); $process.Dispose()

        # A file that somebody holds: the cleanup cannot finish, says so, and can be run again.
        $held = [IO.File]::Open((Join-Path $made.Root 'home\.claude\settings.json'), 'Open', 'Read', 'None')
        $ran = Invoke-It $Script @('-Remove', $made.Root)
        $held.Dispose()
        $still = @(Get-ChildItem -LiteralPath $made.Root -Recurse -Force | ForEach-Object { $_.FullName.Substring($made.Root.Length + 1) })
        Check ($ran.Exit -eq 3 -and $ran.Text -match '(?m)^left: .*settings\.json' -and $ran.Text -notmatch '(?m)^removed' -and ($still -contains $note) -and ($still -contains 'home\.claude\settings.json')) "a file that is held: exit $($ran.Exit); left are: $($still -join ', ')"
        $again = Invoke-It $Script @('-Remove', $made.Root)
        Check ($again.Exit -eq 0 -and -not (Test-Path -LiteralPath $made.Root)) "and once it is let go, the same command removes the rest: exit $($again.Exit)"

        # A directory that is moved away, with a junction in its place, while the cleanup runs. Changed
        # copies do that themselves, at one place in the script each; which one and where to is in
        # their environment. Everything outside is made anew for each.
        $files = $note, 'keep.txt', 'home\.claude\settings.json', '.claude\settings.json', '.claude\notify.sh', '.claude\hooks\secret-guard.sh'
        function New-Outside([string]$Name) {
            $directory = Join-Path $work "outside-$Name"
            foreach ($one in $files) { Set-File (Join-Path $directory $one) "outside: $one" }
            return $directory
        }
        function New-Made([string]$In) {
            $directory = Join-Path $In ('ws-0300-timing-' + [Guid]::NewGuid().ToString('N').Substring(0, 8))
            foreach ($one in $note, 'bin\ws.exe', 'home\.claude\settings.json', 'home\.claude\notify.sh', 'out\report.txt') { Set-File (Join-Path $directory $one) "made: $one" }
            return $directory
        }
        $swap = '[IO.Directory]::Move($env:TRIAL_MOVE, ($env:TRIAL_MOVE + ''-moved'')); [void](New-Item -ItemType Junction -Path $env:TRIAL_MOVE -Value $env:TRIAL_OUTSIDE); Show ''swapped'''
        $free = '[IO.Directory]::SetCurrentDirectory([IO.Path]::GetPathRoot($target)); '
        $noLook = @('return [bool]([IO.File]::GetAttributes($Path) -band [IO.FileAttributes]::ReparsePoint)', 'return $false')
        $loop = '        if ($left -and ('
        $tries = '        for ($try = 1; $try -le 10; $try++) {'
        $attempt = 'try { $entry.Delete(); break } catch {'
        $sleep = 'Start-Sleep -Milliseconds 200'
        $hold = @('    $left = 0', '    $left = 0; $held = [IO.File]::Open((Join-Path $target ''home\.claude\settings.json''), ''Open'', ''Read'', ''None'')')
        $count = @($attempt, 'try { if ($entry.Name -eq ''settings.json'') { Show "attempt $try" }; $entry.Delete(); break } catch {')
        $second = @($sleep, "if (`$held) { ${free}`$held.Dispose(); `$held = `$null; $swap }; $sleep")
        # Puts back what was moved, for the script's own cleanup to remove.
        function Restore-Made([string]$Made, [string]$Moved, [string]$What) {
            if (Test-Path -LiteralPath $Moved) { $item = New-Object IO.DirectoryInfo($Moved); if ($item.Attributes -band [IO.FileAttributes]::ReparsePoint) { $item.Delete() } }
            if ((Test-Path -LiteralPath "$Moved-moved") -and -not (Test-Path -LiteralPath $Moved) -and (Test-Path -LiteralPath ([IO.Path]::GetDirectoryName($Moved)))) { [IO.Directory]::Move("$Moved-moved", $Moved) }
            if ($What) { Remove-Made @{ Root = $Made } $What }
        }

        # 1. At the first entry, before any look. And the same without the looks: a control.
        foreach ($looks in $true, $false) {
            $there = New-Outside "first-$looks"; $listed = Get-Listing $there
            $made = New-Made $temp; $moved = Join-Path $made 'home'
            $pairs = @($loop, ("        if (-not (Test-Path variable:swapped)) { `$swapped = 1; $swap }`r`n" + $loop))
            if (-not $looks) { $pairs += $noLook }
            $ran = Invoke-It (New-Copy "swap-first-$looks" $pairs) @('-Remove', $made) @{ TRIAL_MOVE = $moved; TRIAL_OUTSIDE = $there }
            $same = @(Compare-Object $listed (Get-Listing $there)).Count -eq 0
            if ($looks) { Check ($ran.Exit -eq 3 -and $ran.Text -match 'swapped' -and $ran.Text -match 'there is a link now' -and $same) "a junction put there during the cleanup: exit $($ran.Exit), outside as it was: ${same}: $(Get-StopLine $ran.Text)"; Restore-Made $made $moved 'after that' }
            else { Check (-not $same) 'control: without that look, files outside would have been removed' }
        }
        # 2. Right before the first attempt.
        $there = New-Outside 'attempt'; $listed = Get-Listing $there
        $made = New-Made $temp; $moved = Join-Path $made 'home'
        $ran = Invoke-It (New-Copy 'swap-attempt' (@($tries, ("        if (`$entry.Name -eq 'settings.json') { $free$swap }`r`n" + $tries)) + $count)) @('-Remove', $made) @{ TRIAL_MOVE = $moved; TRIAL_OUTSIDE = $there }
        $same = @(Compare-Object $listed (Get-Listing $there)).Count -eq 0
        Check ($ran.Exit -eq 3 -and $ran.Text -match 'swapped' -and $ran.Text -notmatch 'attempt' -and $ran.Text -match 'there is a link now' -and $same) "a junction put there right before the first attempt: exit $($ran.Exit), outside as it was: ${same}: $(Get-StopLine $ran.Text)"
        Restore-Made $made $moved 'after that'
        # 3. THE REGRESSION: the first attempt fails, for the file is held; before the second one its
        # parent's parent is a junction. In a directory that the script itself made.
        $there = New-Outside 'retry'; $listed = Get-Listing $there
        $made = Invoke-It $Script $archives; $moved = Join-Path $made.Root 'home'
        $ran = Invoke-It (New-Copy 'swap-retry' ($hold + $count + $second)) @('-Remove', $made.Root) @{ TRIAL_MOVE = $moved; TRIAL_OUTSIDE = $there }
        $gone = @(Compare-Object $listed (Get-Listing $there) | ForEach-Object { ($_.InputObject -split '\|')[0] } | Sort-Object -Unique)
        $kept = Test-Path -LiteralPath "$moved-moved\.claude\settings.json"
        Check ($ran.Exit -eq 3 -and $ran.Text -match '(?s)attempt 1.*swapped' -and $ran.Text -notmatch 'attempt 2' -and $ran.Text -match 'there is a link now' -and $gone.Count -eq 0 -and $kept) "REGRESSION, a junction put there between the first attempt, which fails, and the second: exit $($ran.Exit); attempts: $(@($ran.Text -split "`n" | Where-Object { $_ -like 'attempt*' }) -join ', '); lost outside: $($gone.Count) of $($listed.Count) ($($gone -join ', ')); $(Get-StopLine $ran.Text)"
        Restore-Made $made.Root $moved 'after that'
        # 4. The same for a directory above the one that is removed: AppData of a made-up profile.
        $person = Join-Path $temp 'trial-person-a'; $moved = Join-Path $person 'AppData'
        [void][IO.Directory]::CreateDirectory((Join-Path $moved 'Local\Temp'))
        $made = New-Made (Join-Path $moved 'Local\Temp')
        $there = Join-Path $work 'outside-above'
        Copy-Item -LiteralPath $moved -Destination $there -Recurse; $listed = Get-Listing $there
        $list = '    $directory = [string]$key.GetValue(''ProfileImagePath'', '''', [Microsoft.Win32.RegistryValueOptions]::DoNotExpandEnvironmentNames)'
        $elsewhere = @($list, '    $directory = $env:TRIAL_PROFILE')
        $ran = Invoke-It (New-Copy 'swap-above' ($hold + $count + $second + $elsewhere)) @('-Remove', $made) @{ TRIAL_MOVE = $moved; TRIAL_OUTSIDE = $there; TRIAL_PROFILE = $person }
        $gone = @(Compare-Object $listed (Get-Listing $there)).Count
        Check ($ran.Exit -eq 3 -and $ran.Text -match '(?s)attempt 1.*swapped' -and $ran.Text -notmatch 'attempt 2' -and $ran.Text -match 'there is a link now' -and $gone -eq 0) "REGRESSION, the same with a directory above the one that is removed: exit $($ran.Exit); lost outside: $gone of $($listed.Count); $(Get-StopLine $ran.Text)"
        Restore-Made $made $moved ''
        # 5. A link on the way to the Temp directory, from the start.
        $person = Join-Path $temp 'trial-person-b'; $behind = Join-Path $work 'real-b'
        [void][IO.Directory]::CreateDirectory($person); [void][IO.Directory]::CreateDirectory((Join-Path $behind 'Local\Temp'))
        $name = [IO.Path]::GetFileName((New-Made (Join-Path $behind 'Local\Temp'))); $listed = Get-Listing $behind
        [void](New-Item -ItemType Junction -Path (Join-Path $person 'AppData') -Value $behind)
        $copy = New-Copy 'link-above' $elsewhere
        $ran = Invoke-It $copy @('-Remove', "$person\AppData\Local\Temp\$name") @{ TRIAL_PROFILE = $person }
        $gone = @(Compare-Object $listed (Get-Listing $behind)).Count
        Check ($ran.Exit -eq 3 -and $ran.Text -match 'KEPT, nothing was removed: there is a link on the way to the Temp directory' -and $gone -eq 0) "REGRESSION, a link on the way to the Temp directory, cleanup: exit $($ran.Exit); lost: $gone of $($listed.Count); $(Get-StopLine $ran.Text)"
        $listed = Get-Listing $behind
        $ran = Invoke-It $copy $archives @{ TRIAL_PROFILE = $person }
        Check ($ran.Exit -eq 3 -and $ran.Text -match 'there is a link on the way to the Temp directory: nothing was made' -and -not $ran.Root -and @(Compare-Object $listed (Get-Listing $behind)).Count -eq 0) "and the run itself: exit $($ran.Exit), nothing made: $(Get-StopLine $ran.Text)"
        # 6. Between the look and the deletion that follows it.
        $there = New-Outside 'held'; $listed = Get-Listing $there
        $made = New-Made $temp; $moved = Join-Path $made 'home'
        $ran = Invoke-It (New-Copy 'swap-held' @($attempt, "try { if (`$entry.Name -eq 'settings.json') { try { $swap } catch { Show `"not swapped: `$(`$_.Exception.Message)`" } }; `$entry.Delete(); break } catch {")) @('-Remove', $made) @{ TRIAL_MOVE = $moved; TRIAL_OUTSIDE = $there }
        $gone = @(Compare-Object $listed (Get-Listing $there)).Count
        Check ($ran.Exit -eq 0 -and $ran.Text -match 'not swapped: ' -and $gone -eq 0 -and -not (Test-Path -LiteralPath $made)) "a directory that is to be moved away between the look and the deletion: exit $($ran.Exit); lost outside: $gone of $($listed.Count); $(($ran.Text -split "`n") | Where-Object { $_ -like '*swapped*' })"
        if (Test-Path -LiteralPath $made) { Restore-Made $made $moved 'after that' }
        # 7. What is left, as the script's own comment says: the directory that the entry is in is not
        # moved, but emptied, and then made a junction where it is, all that between the look and the
        # deletion. That one file is lost; and the next look sees the link.
        $there = New-Outside 'emptied'; $listed = Get-Listing $there
        $made = New-Made $temp; $moved = Join-Path $made 'home\.claude'
        $empty = 'foreach ($one in [IO.Directory]::GetFiles($env:TRIAL_MOVE)) { [IO.File]::Move($one, (Join-Path ($env:TRIAL_MOVE + ''-moved'') ([IO.Path]::GetFileName($one)))) }'
        $turn = "[void][IO.Directory]::CreateDirectory((`$env:TRIAL_MOVE + '-moved')); $empty; try { [void](New-Item -ItemType Junction -Path `$env:TRIAL_MOVE -Value `$env:TRIAL_OUTSIDE); Show 'turned' } catch { Show `"without -Force: `$(`$_.Exception.Message)`"; [void](New-Item -ItemType Junction -Force -Path `$env:TRIAL_MOVE -Value `$env:TRIAL_OUTSIDE); Show 'turned, with -Force' }"
        $ran = Invoke-It (New-Copy 'swap-emptied' @($attempt, "try { if (`$entry.Name -eq 'settings.json') { try { $turn } catch { Show `"not turned: `$(`$_.Exception.Message)`" } }; `$entry.Delete(); break } catch {")) @('-Remove', $made) @{ TRIAL_MOVE = $moved; TRIAL_OUTSIDE = (Join-Path $there '.claude') }
        $gone = @(Compare-Object $listed (Get-Listing $there) | ForEach-Object { ($_.InputObject -split '\|')[0] } | Sort-Object -Unique)
        Check ($ran.Exit -eq 3 -and $ran.Text -match '(?m)^turned' -and $gone.Count -eq 1 -and $ran.Text -match 'there is a link now') "control, what is left: its directory emptied and made a junction where it is, between the look and the deletion: exit $($ran.Exit); lost outside: $($gone.Count) of $($listed.Count) ($($gone -join ', ')); $(@(($ran.Text -split "`n") | Where-Object { $_ -match 'turned|Force' }) -join ', '); $(Get-StopLine $ran.Text)"
        Restore-Made $made $moved 'after that'
    }
}

$realAfter = Get-Real
Check (@(Compare-Object $realBefore $realAfter).Count -eq 0) "the $($realBefore.Count) places that count as real in this profile are as they were"
if ($Part -ne 'cleanup') {
    $new = @(Get-ChildItem -LiteralPath $temp -Force | ForEach-Object Name | Where-Object { $tempBefore -notcontains $_ -and $_ -like 'ws-0300-timing*' })
    Check ($new.Count -eq 0) 'nothing of the script is left in the Temp directory'
}
Say "part ${Part}: $script:failures failed"
if ($script:failures) { exit 1 }
