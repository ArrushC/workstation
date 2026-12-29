<#
ws-0300-timing.ps1: how long the released ws 0.3.0 takes for `ws claude-settings` when there is
nothing to change, on this PC. For Windows PowerShell 5.1. Run it by hand, from an ordinary (not
an administrator's) prompt:

    powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\ws-0300-timing.ps1

and, once the results have been looked at, with the directory that it named:

    powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\ws-0300-timing.ps1 -Remove <directory>

What it does, all of it in one new directory in AppData\Local\Temp of your profile (where that is
comes from Windows' own list of profiles; no variable of this window is asked):
  1. downloads two published archives from github.com (or takes them from you: -WsArchive,
     -TimerArchive): ws 0.3.0, and hyperfine 2.0.0, the timer that the WSL experiment used;
  2. holds each archive, and the program in it, to the SHA-256 written below, before anything of
     it is started;
  3. makes a home, settings, state, configuration and temporary directories of its own, with
     made-up settings, and writes the three files of the repository that ws reads (they stand in
     this script, and are held to their SHA-256 too);
  4. starts ws there: one merge, one run with nothing to change, then through the timer 5 runs
     that are not counted and 100 that are, and the same number of `ws --version` to compare with;
  5. compares every file before and after those runs, and prints a report to be sent back.

Only a run that ends with 0 counts. If the merge, the run with nothing to change, or any run that
the timer starts ends otherwise (one of the 5 that are not counted too), or if a file changed
meanwhile, the report says so and has no figures.

The figures: the median of the 100 times is the mean of the 50th and the 51st in order of size. The
p95 is the 95th in that order (the nearest rank: 95 of the 100 took that long or less).

What it does not do: install, update or activate anything; start mise, or the ws, hyperfine or
Claude Code that are installed here; read or write your settings, your checkout or what ws keeps
for you; write to the Windows registry; ask for administrator's rights; change the endpoint protection or go around it. If that
refuses a program, the script stops and says so.

What is started gets an environment made here, with nothing of yours in it. That is no sandbox:
ws itself also looks, only reading, for the settings that an administrator can put into
C:\Program Files\ClaudeCode, as it always does. If those stop the hooks that guard Claude Code, or
cannot be read, ws ends with 3, and nothing is timed. What is in them is never shown.

The report has no name of this PC, of you, or of a path in it.
#>
[CmdletBinding(DefaultParameterSetName = 'Measure')]
param(
    [Parameter(ParameterSetName = 'Measure')][string]$WsArchive = '',
    [Parameter(ParameterSetName = 'Measure')][string]$TimerArchive = '',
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

$Says = 'ws 0.3.0 (e5c6648b3902)'
$Runs = 100
$Warmup = 5
$Objective = 60
$WsRelease = @{
    Url     = 'https://github.com/ArrushC/workstation/releases/download/ws-v0.3.0/ws-0.3.0-x86_64-pc-windows-msvc.zip'
    Archive = '3e37a8d6b45265270d879ab7a477d806f83aff3cc7638d8fb97f29cc73fe481f'
    Entry   = 'ws.exe'
    Program = 'ba032b6a6a430b23335720431ec3d3abb93cde600ddcc92ba759f97abfbc3f99'
}
$TimerRelease = @{
    Url     = 'https://github.com/sharkdp/hyperfine/releases/download/v2.0.0/hyperfine-v2.0.0-x86_64-pc-windows-msvc.zip'
    Archive = '3dec51acee1060908e67948838d6bc0a7aacde0774acebfa4afb220dcf0bc078'
    Entry   = 'hyperfine-v2.0.0-x86_64-pc-windows-msvc/hyperfine.exe'
    Program = 'e42ed192500a7191296b95d7b60d3a3466423535c7ba2b7d0e97ab389cfec5ca'
}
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
        elseif ($name -notmatch '\Aws-0300-timing-[0-9a-f]{8}\z') { $kept = 'its name is not one that this script gives' }
        elseif (-not [IO.Directory]::Exists($target)) { $kept = 'there is no such directory' }
        elseif (-not [IO.File]::Exists((Join-Path $target 'made-by-ws-0300-timing.txt'))) { $kept = 'the note that this script leaves in its directory is not there' }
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
    $note = Join-Path $target 'made-by-ws-0300-timing.txt'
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
$root = Join-Path $base ('ws-0300-timing-' + [Guid]::NewGuid().ToString('N').Substring(0, 8))
if ([IO.Directory]::Exists($root) -or [IO.File]::Exists($root)) { throw 'the new directory is there already' }
$at = @{}
foreach ($name in 'get', 'bin', 'none', 'home', 'state', 'config', 'temp', 'run', 'local', 'roaming', 'xdg', 'repo', 'out') { $at[$name] = Join-Path $root $name }
[void][IO.Directory]::CreateDirectory($root)
[IO.File]::WriteAllText((Join-Path $root 'made-by-ws-0300-timing.txt'), "Made by ws-0300-timing.ps1. Remove it with: -Remove `"$root`"`r`n", $Plain)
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

# --- the two programs ----------------------------------------------------------------------------
[Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12
[void][Reflection.Assembly]::LoadWithPartialName('System.IO.Compression')
[void][Reflection.Assembly]::LoadWithPartialName('System.IO.Compression.FileSystem')

function Get-Program([hashtable]$What, [string]$Given, [string]$Program) {
    $archive = Join-Path $at.get ([IO.Path]::GetFileName(([Uri]$What.Url).AbsolutePath))
    try {
        if ($Given) { [IO.File]::Copy([IO.Path]::GetFullPath($Given), $archive) }
        else {
            Show "downloading $($What.Url)"
            $client = New-Object Net.WebClient
            try { $client.DownloadFile($What.Url, $archive) } finally { $client.Dispose() }
        }
    } catch { Stop-Here "the archive of $Program could not be had. You can download it in a browser from $($What.Url) and give its path: -WsArchive, -TimerArchive" $_.Exception.Message }
    if ((Get-Sha256 ([IO.File]::ReadAllBytes($archive))) -ne $What.Archive) { Stop-Here "the archive of $Program is not the published one: nothing in it was started" }
    $path = Join-Path $at.bin $Program
    $zip = [IO.Compression.ZipFile]::OpenRead($archive)
    try {
        $entry = $zip.GetEntry($What.Entry)
        if (-not $entry) { Stop-Here "$Program is not in its archive" }
        [IO.Compression.ZipFileExtensions]::ExtractToFile($entry, $path, $false)
    } finally { $zip.Dispose() }
    try { $sum = Get-Sha256 ([IO.File]::ReadAllBytes($path)) } catch { Stop-Here "$Program cannot be read once it was unpacked (does the endpoint protection hold it?)" $_.Exception.Message }
    if ($sum -ne $What.Program) { Stop-Here "$Program is not the published one: it was not started" }
    return $path
}
$wsProgram = Get-Program $WsRelease $WsArchive 'ws.exe'
$timerProgram = Get-Program $TimerRelease $TimerArchive 'hyperfine.exe'

# --- the world -----------------------------------------------------------------------------------
# The repository's three files that ws reads, at af6f6714 (the same as in the WSL experiment).
$ConfigToml = @'
# ~/.config/mise/config.toml <U+2014> this repository IS mise's global config dir.
#
# Which files load is picked by miserc.toml's `env` (written by
# scripts/lib/mise-env.sh; an exported MISE_ENV overrides it):
#   config.toml          always            (every host: both-OS tools, dotfiles, vars)
#   config.linux.toml    linux             (the Linux toolbelt, dotfiles and host state)
#   config.windows.toml  windows           (Windows-only dotfiles and winget apps)
#   config.local.toml    always, git-ignored <U+2014> per-host overrides
# Pins live here and in mise.lock (URLs + sha256 per platform). Bump with
# `scripts/bump-versions.sh` (`mise run bump-versions`).
min_version = "2026.12.0"

# Installs read the lock files and never rewrite them. Each OS's mise rewrites the
# other OS's entries for tools with per-platform options (DevToys, yazi, atuin, delta):
# Windows reorders them, Linux drops them. That dirties the checkout, and the next
# wsu's `git pull --ff-only` fails. `mise lock` (bump-versions) still writes. A pin
# with no lock entry for this platform won't install, so refresh the locks first.
# Lock-file-off installs (CI's shfmt/gitleaks, the bumper's uv) set MISE_LOCKED=0.
[settings]
locked = true

[vars]
# Host pins that tasks read via `#MISE env={X="{{ vars.x }}"}`;
# scripts/check-invariants.sh asserts the dual-edits.
vcpkg_version = "2026.10.16"     # microsoft/vcpkg release tag checked out by tasks/vcpkg
zjstatus_zellij_floor = "0.45.0" # zjstatus' stated zellij floor; check-invariants asserts tools.zellij >= this (not a pin <U+2014> never bumped by the bumper)

[tools]
"github:ArrushC/workstation" = { version = "0.2.0", version_prefix = "ws-v", platforms = { linux-x64 = { asset_pattern = "ws-{{version}}-x86_64-unknown-linux-musl.tar.gz" }, windows-x64 = { asset_pattern = "ws-{{version}}-x86_64-pc-windows-msvc.zip" } } }
# Install the full toolbelt by default on every supported host.
# Tools for both OSes (%USERPROFILE%\.config\mise is this same checkout on Windows).
# Windows-only entries carry `os = ["windows"]`; Linux-only tools live in config.linux.toml.
starship = "1.27.0"
process-compose = "1.124.0"
restic = "0.20.0"
hyperfine = "2.0.0"
# helix on Windows: aqua's archive carries runtime/ beside hx, so no HELIX_RUNTIME. Linux
# takes conda-forge's build (config.linux.toml): the GitHub archive needs glibc 2.34, past
# EL8's 2.28, and conda-forge has no Windows build.
helix = { version = "25.07.1", os = ["windows"] }
# Neovim on Windows (Linux: github:neovim/neovim-releases in config.linux.toml). The short
# name `neovim` resolves to vfox; aqua installs nvim-win64.zip (runtime/ and win32yank.exe
# in its bin/), per-user, unlike winget's machine-scope MSI.
"aqua:neovim/neovim" = { version = "0.12.5", os = ["windows"] }
# nvim-treesitter's parser builds (Linux: conda:tree-sitter-cli). An MSVC build: ws.treesitter
# points its cc-rs at llvm-mingw's clang (CC + CFLAGS_x86_64_pc_windows_msvc).
tree-sitter = { version = "0.27.0", os = ["windows"] }
# C/C++ toolchain on Windows, no admin: clang/clang++ (also as cc, gcc, g++), clangd,
# clang-format, clang-tidy, lldb-dap, lld, mingw32-make; UCRT, LLVM 23. ~180 MB zip, ~715 MB.
"github:mstorsjo/llvm-mingw" = { version = "20261006", os = ["windows"], asset_pattern = "llvm-mingw-{{version}}-ucrt-x86_64.zip" }
# clice: the C/C++ language server workstation-lsp registers (`clice serve`), and Zed's on
# Linux. The archive keeps its own clang headers in lib/ beside bin/. The gnu build needs
# glibc 2.16 (EL8 has 2.28); the patterns skip each release's .vsix and .symbols assets.
"github:clice-io/clice" = { version = "1.0.0", platforms = { linux-x64 = { asset_pattern = "clice-{{version}}.x86_64-unknown-linux-gnu.tar.gz" }, windows-x64 = { asset_pattern = "clice-{{version}}.x86_64-w64-mingw32.zip" } } }
cmake = { version = "4.4.4", os = ["windows"] }   # Neovim's :Make/:CMakeConfigure (Linux: dnf cmake)
ninja = { version = "1.13.2", os = ["windows"] }  # CMake's generator (Linux: dnf ninja-build)
jq = "1.8.2"
gh = "2.106.0"
# The zsh toolbelt Nushell on Windows shares (pickers, z/zi, Ctrl-R history, eza listings, delta pager).
fzf = "0.75.0"
zoxide = "0.10.0"
fd = "10.5.2"
bat = "0.26.1"
eza = "0.23.5"
ripgrep = "16.0.0"
# aqua's Linux builds are gnu (GLIBC_2.29+, past EL8's 2.28), so Linux pins musl; Windows takes the msvc zip.
"github:dandavison/delta" = { version = "0.22.0", platforms = { linux-x64 = { asset_pattern = "delta-{{version}}-x86_64-unknown-linux-musl.tar.gz" }, windows-x64 = { asset_pattern = "delta-{{version}}-x86_64-pc-windows-msvc.zip" } } }
"github:sxyazi/yazi" = { version = "26.9.1", platforms = { linux-x64 = { asset_pattern = "yazi-x86_64-unknown-linux-musl.zip" }, windows-x64 = { asset_pattern = "yazi-x86_64-pc-windows-msvc.zip" } } }
"github:atuinsh/atuin" = { version = "18.25.1", platforms = { linux-x64 = { asset_pattern = "atuin-x86_64-unknown-linux-musl.tar.gz" }, windows-x64 = { asset_pattern = "atuin-x86_64-pc-windows-msvc.zip" } } }
# uv: builds the python-env venv (on mise's python, below). Pinned >= 0.12.10 because
# `mise lock` refuses Python dependency locks (pypi:/pipx: tools) below that.
uv = "0.13.10"
# python: interpreter for the dependency-locked pypi: tools (without it mise
# falls back to the system 3.9 and glances/harlequin refuse to install) and
# for python-env's venv (tasks/python-env; bootstrap.ps1 on Windows). It shadows
# `python3` in mise-activated shells; the system interpreter stays /usr/bin/python3.
python = "3.14.8"

# --- language servers, runtimes and the personal toolbelt ---

# Language-server dependencies live in environments/lsp/package-lock.json.
# The post-tools task refreshes their launchers without reinstalling Node.
node = "26.13.1"
go = "1.27.4"
"go:golang.org/x/tools/gopls" = "0.24.0"
lua-language-server = "3.19.2"
"pypi:basedpyright" = "1.40.2"
# CCometixLine (`ccline`): the Claude Code status line, one static Rust binary (Linux: the musl
# build) that every refresh starts. settings.enforced.json runs it as ~/.claude/ccline/ccline,
# which tasks/claude links to this install (Windows: scripts/claude-skills.nu copies it), so
# no session reaches it through mise's shim (that starts mise per refresh: 1.5 s of CPU
# against 10 ms). Its config is the ~/.claude/ccline/config.toml entry below.
"github:Haleclipse/CCometixLine" = { version = "2.0.1", platforms = { linux-x64 = { asset_pattern = "ccline-linux-x64-static.tar.gz" }, windows-x64 = { asset_pattern = "ccline-windows-x64.zip" } } }
# oh-my-mermaid (`omm`): architecture docs as Mermaid diagrams in a repo's .omm/, written by
# its Claude Code plugin's /omm-scan (tasks/claude installs the plugin on Linux; Windows:
# `omm setup claude`). aube refuses it on weekly downloads (<1000): 0.2.0's npm provenance
# traces to the v0.2.0 tag of oh-my-mermaid/oh-my-mermaid.
"npm:oh-my-mermaid" = { version = "0.2.0", allow_low_downloads = true }
# archify: a Claude Code skill (SKILL.md + a Node renderer, no npm dependencies) for
# interactive HTML architecture/workflow/sequence diagrams. The release zip is the skill
# directory; tasks/claude (Linux) links ~/.claude/skills/archify to it, scripts/claude-skills.nu
# (Windows) copies it there. Its update reminder is off (settings.enforced.json env).
"github:tt-a1i/archify" = { version = "3.3.2", asset_pattern = "archify.zip" }
"github:ryanoasis/nerd-fonts" = { version = "3.5.1", asset_pattern = "JetBrainsMono.tar.xz" }   # JetBrainsMono Nerd Font, the only pin: tasks/fonts (Linux) and bootstrap.ps1 (Windows, via scripts/install-nerd-fonts.ps1) install its TTFs
opencode = "2.4.2"
"github:can1357/oh-my-pi" = "19.2.1"   # bare per-platform binary asset; Linux auto-strips the suffix to `omp` (bin= would make a non-.exe file on Windows)
# codex: OpenAI's coding agent. aqua takes its codex-package archive: static musl on Linux
# (EL8-safe), msvc on Windows; about 520 MB, nearly all the binary. Only the package's bin/ is
# on PATH, so its bundled rg and bwrap don't shadow ours. Installed by mise it never updates
# itself, but it still shows GitHub's newer release at startup. Its update check and analytics
# stay at codex's defaults: both live in ~/.codex/config.toml, codex's own file, and a mise
# block there would swallow the tables codex appends (`codex mcp add` writes inside the
# markers). mise's version mirror can lag codex's releases (GitHub's full release list times
# out), so the weekly bump may miss one: bump it by hand then.
codex = "0.172.0"
# jcode: a Rust coding-agent harness (not in mise's registry). The Linux build needs glibc 2.17;
# its archive holds the binary and a launcher script that runs it by name, so the launcher
# becomes `jcode`. Release builds update themselves and send usage telemetry (an install
# event on first run; provider OAuth account emails since 2026-10-14): [env] below and the
# ~/.jcode/no_telemetry marker ([dotfiles]) turn both off, and the weekly bump moves the pin.
# Its Claude subscription login reuses Claude Code's OAuth client, which Anthropic's terms
# restrict for third-party tools: give it an API key or another provider instead.
"github:1jehuang/jcode" = { version = "0.99.1", platforms = { linux-x64 = { asset_pattern = "jcode-linux-x86_64.tar.gz", rename_exe = { "jcode-linux-x86_64" = "jcode" } }, windows-x64 = { asset_pattern = "jcode-windows-x86_64.tar.gz", rename_exe = { "jcode-windows-x86_64.exe" = "jcode.exe" } } } }
"github:DevToys-app/DevToys" = { version = "2.0.9.0", platforms = { linux-x64 = { asset_pattern = "devtoys.cli_linux_x64_portable.zip", rename_exe = { "DevToys.CLI" = "devtoys.cli" } }, windows-x64 = { asset_pattern = "devtoys.cli_win_x64_portable.zip" } } }   # CLI only; per-platform assets
nushell = { version = "0.113.1", os = ["windows"] }   # Windows default shell (WT); launched via %LOCALAPPDATA%\mise\shims\nu.exe
# PowerShell 7: what bootstrap.ps1 hands over to after its Windows PowerShell 5.1 seed (clone,
# mise, this pin), and what every .ps1 task and wsu run on. Per-user zip, no UAC; winget's
# package is a machine-wide MSI and the Store's can't be started from WSL.
powershell = { version = "7.7.0", os = ["windows"] }
"github:carapace-sh/carapace-bin" = { version = "1.8.0", os = ["windows"], asset_pattern = "carapace-bin_{{version}}_windows_amd64.zip" }   # Nushell's Tab completion for ~1000 CLIs (config.nu's external completer)
# dnGrep and LogExpert (portable GUI tools) are not installed. Uncommenting a pin brings it
# back (its mise.lock entry is kept), with the matching line in bootstrap.ps1's $MiseShortcuts
# and, for dnGrep, the Invoke-DnGrepConfig call.
# "github:dnGrep/dnGrep" = { version = "5.0.30.0", os = ["windows"], asset_pattern = "dnGrep.{{version}}.x64.zip" }   # GUI grep; Start Menu shortcut + settings seed by bootstrap.ps1
# "github:LogExperts/LogExpert" = { version = "1.41.0", os = ["windows"], asset_pattern = "LogExpert.{{version}}.zip" }   # GUI log viewer (needs the .NET 10 Desktop Runtime); Start Menu shortcut by bootstrap.ps1

# jcode (above) checks only that each is set (telemetry: to anything but 0/false/no/off), and
# reads them in every shell mise activates and through its shims, on both OSes. A launch
# outside mise's environment still finds the telemetry marker; mise owns the version.
[env]
JCODE_NO_AUTO_UPDATE = "1"
JCODE_NO_TELEMETRY = "1"

# ---------------------------------------------------------------------------
# [dotfiles]: `template` for .tera sources, `copy` for everything else, never
# symlink (apps on both OSes replace symlinks). Deployed files are independent
# copies: record a live edit back with `wsr` (`mise dot add --changed`), or
# `mise dot add <dir>` for a directory entry. Entries here load on every host,
# so only files meaningful on both OSes belong here; the rest live in the
# token-gated config.*.toml file that loads them (file map above).
# ---------------------------------------------------------------------------
[dotfiles]
# OS-branches internally: gh credential helper on Linux (gh, config.linux.toml);
# Git Credential Manager on Windows (ships with Git for Windows, a prerequisite
# bootstrap.ps1 checks but does not install).
"~/.gitconfig" = { source = "dotfiles/gitconfig.tera", mode = "template" }
# OS-branches internally: the ControlMaster block is non-Windows only. Template
# mode propagates the 0644 source mode; the post-dotfiles hook (config.linux.toml)
# chmods the target to 600.
"~/.ssh/config" = { source = "dotfiles/ssh/config.tera", mode = "template" }
# Same path on both OSes.
"~/.config/starship.toml" = { source = "dotfiles/config/starship.toml", mode = "copy" }
# atuin's Ctrl-R picker in Catppuccin Mocha (mauve); atuin reads ~/.config/atuin on
# Windows too. The theme file is new (copy); config.toml is atuin's own (it writes a
# default on first run and never rewrites it), so the [theme] table is a marker block.
"~/.config/atuin/themes/catppuccin-mocha-mauve.toml" = { source = "dotfiles/config/atuin/themes/catppuccin-mocha-mauve.toml", mode = "copy" }
"~/.config/atuin/config.toml/theme" = { source = "dotfiles/config/atuin/theme.toml", template = "tera" }

# ~/.claude tree. Directory mode 700 is restored by the post-dotfiles hook
# (config.linux.toml), since copy can't express a directory's mode. settings.json is
# merged by scripts/lib/claude-settings-merge.sh and settings.local.json is seeded if
# absent by tasks/bootstrap; neither is a [dotfiles] entry because Claude Code
# rewrites them. CLAUDE.md is the file agents are nudged to edit directly: `wsa`'s
# drift check (see CLAUDE.md) stops an apply from silently discarding such an edit.
"~/.claude/CLAUDE.md" = { source = "dotfiles/claude/CLAUDE.md", mode = "copy" }
"~/.claude/hooks" = { source = "dotfiles/claude/hooks", mode = "copy", exclude = [".vendor", ".gitkeep"] }   # dangerous-command-guard.sh, secret-guard.sh <U+2014> both git mode 755; copy on a directory leaves unmanaged hooks (e.g. herdr-agent-state.sh) alone
"~/.claude/notify.sh" = { source = "dotfiles/claude/notify.sh", mode = "copy" }   # git mode 755; copy preserves the git-tracked executable bit from the source
# agents/commands are the two directories the user adds files to directly; capture
# a live addition with `mise dot add <dir>` (see CLAUDE.md).
"~/.claude/agents" = { source = "dotfiles/claude/agents", mode = "copy", exclude = [".vendor", ".gitkeep"] }
"~/.claude/commands" = { source = "dotfiles/claude/commands", mode = "copy", exclude = [".vendor", ".gitkeep"] }
"~/.claude/skills" = { source = "dotfiles/claude/skills", mode = "copy", exclude = [".vendor", ".gitkeep", "gob"] }   # workstation-lsp/ (.claude-plugin/plugin.json, .lsp.json, SKILL.md); copy so unmanaged skill dirs (e.g. computer-use, orca-cli, orchestration) survive. gob/ is its own entry in config.linux.toml (no Windows build)
# Claude Code's theme (selected by settings.enforced.json's "theme") and keybindings. Copy on
# the directory so a theme made in /theme survives; a live keybindings edit goes back with wsr.
"~/.claude/themes" = { source = "dotfiles/claude/themes", mode = "copy", exclude = [".vendor", ".gitkeep"] }
"~/.claude/keybindings.json" = { source = "dotfiles/claude/keybindings.json", mode = "copy" }
# The status line's config (ccline reads ~/.claude/ccline on both OSes and keeps its runtime
# state in state/ beside it, which stays unmanaged, as does the ccline link or copy there). Edit the source (`wse`), not through
# `ccline -c`: that screen can also rewrite ~/.claude/settings.json's statusLine.
"~/.claude/ccline/config.toml" = { source = "dotfiles/claude/ccline/config.toml", mode = "copy" }
# jcode's file opt-out from telemetry ([env]'s JCODE_NO_TELEMETRY covers what mise launches):
# jcode only checks that ~/.jcode/no_telemetry exists. `jcode telemetry enable` deletes it,
# which `wss` then reports and the next `wsa` restores.
"~/.jcode/no_telemetry" = { source = "dotfiles/jcode/no_telemetry", mode = "copy" }

# Repo-maintenance tasks, run from this checkout. Tasks with real logic are
# files in tasks/.
# lint is tasks/lint: it checks the checkout it is run from (a worktree's commit hook included).

[tasks.fmt]
description = "shfmt -w -i 2 over the first-party shell scripts (the list lint checks)"
dir = "{{ xdg_config_home }}/mise"
run = "shfmt -w -i 2 $(scripts/check-invariants.sh --shell-files)"

[tasks.secrets]
description = "Scan the working tree for committed secrets (gitleaks)"
dir = "{{ xdg_config_home }}/mise"
run = "gitleaks dir --no-banner --redact -c .gitleaks.toml ."

[tasks.ps-lint]
description = "PSScriptAnalyzer over the .ps1 scripts (skipped without pwsh; CI always runs it)"
dir = "{{ xdg_config_home }}/mise"
run = "if command -v pwsh >/dev/null 2>&1; then pwsh scripts/check-ps.ps1; else echo 'pwsh not installed: skipped (CI runs PowerShell lint)'; fi"

[tasks.bump-versions]
description = "Bump tool pins and [vars] pins against upstream and refresh the lock files (--dry-run previews)"
dir = "{{ xdg_config_home }}/mise"
run = "scripts/bump-versions.sh"

[tasks.install-hooks]
description = "Install mise's generated git pre-commit hook (runs mise run lint); once per clone"
dir = "{{ xdg_config_home }}/mise"
run = [
  "git config --unset core.hooksPath || true",
  "mise generate git-pre-commit --task lint --write",
]
'@
$Seed = @'
{
  "model": "opus[1m]",
  "effortLevel": "xhigh",
  "editorMode": "normal",
  "tui": "fullscreen",
  "verbose": true
}
'@
$Enforced = @'
{
  "statusLine": {
    "type": "command",
    "command": "~/.claude/ccline/ccline"
  },
  "theme": "custom:catppuccin-mocha",
  "idleCompaction": false,
  "skipAutoPermissionPrompt": true,
  "skipWorkflowUsageWarning": true,
  "remoteControlAtStartup": true,
  "agentPushNotifEnabled": true,
  "inputNeededNotifEnabled": true,
  "env": {
    "ARCHIFY_UPDATE_CHECK_DISABLED": "1"
  },
  "hooks": {
    "PreToolUse": [
      {
        "matcher": "Edit|Write|MultiEdit|Read|Bash",
        "hooks": [
          { "type": "command", "command": "\"$HOME/.claude/hooks/secret-guard.sh\"" }
        ]
      },
      {
        "matcher": "Bash",
        "hooks": [
          { "type": "command", "command": "\"$HOME/.claude/hooks/dangerous-command-guard.sh\"" }
        ]
      }
    ],
    "Notification": [
      {
        "matcher": "permission_prompt",
        "hooks": [
          { "type": "command", "command": "\"$HOME/.claude/notify.sh\" 'Claude Code' 'needs your approval' < /dev/null" }
        ]
      },
      {
        "matcher": "idle_prompt",
        "hooks": [
          { "type": "command", "command": "\"$HOME/.claude/notify.sh\" 'Claude Code' 'waiting for your next prompt' < /dev/null" }
        ]
      }
    ]
  },
  "permissions": {
    "allow": [
      "WebSearch",
      "WebFetch",
      "Bash(git status:*)",
      "Bash(git log:*)",
      "Bash(git diff:*)",
      "Bash(git show:*)",
      "Bash(git branch:*)",
      "Bash(git blame:*)",
      "Bash(git ls-files:*)",
      "Bash(git ls-tree:*)",
      "Bash(git stash list:*)",
      "Bash(git remote:*)",
      "Bash(git tag:*)",
      "Bash(git rev-parse:*)",
      "Bash(git describe:*)",
      "Bash(git shortlog:*)",
      "Bash(git grep:*)",
      "Bash(git check-ignore:*)",
      "Bash(git worktree list:*)",
      "Bash(svn status:*)",
      "Bash(svn log:*)",
      "Bash(svn diff:*)",
      "Bash(svn info:*)",
      "Bash(svn cat:*)",
      "Bash(svn list:*)",
      "Bash(svn blame:*)",
      "Bash(svn propget:*)",
      "Bash(svn proplist:*)",
      "Bash(cat:*)",
      "Bash(ls:*)",
      "Bash(find:*)",
      "Bash(grep:*)",
      "Bash(rgrep:*)",
      "Bash(rg:*)",
      "Bash(fd:*)",
      "Bash(bat:*)",
      "Bash(eza:*)",
      "Bash(sg:*)",
      "Bash(tree:*)",
      "Bash(head:*)",
      "Bash(tail:*)",
      "Bash(wc:*)",
      "Bash(stat:*)",
      "Bash(file:*)",
      "Bash(readlink:*)",
      "Bash(realpath:*)",
      "Bash(dirname:*)",
      "Bash(basename:*)",
      "Bash(pwd:*)",
      "Bash(du:*)",
      "Bash(df:*)",
      "Bash(echo:*)",
      "Bash(printf:*)",
      "Bash(sort:*)",
      "Bash(uniq:*)",
      "Bash(cut:*)",
      "Bash(tr:*)",
      "Bash(sed:*)",
      "Bash(awk:*)",
      "Bash(jq:*)",
      "Bash(yq:*)",
      "Bash(diff:*)",
      "Bash(delta:*)",
      "Bash(difft:*)",
      "Bash(sd:*)",
      "Bash(choose:*)",
      "Bash(mlr:*)",
      "Bash(qsv:*)",
      "Bash(datamash:*)",
      "Bash(patch --dry-run:*)",
      "Bash(uname:*)",
      "Bash(date:*)",
      "Bash(whoami:*)",
      "Bash(id:*)",
      "Bash(which:*)",
      "Bash(type:*)",
      "Bash(ps:*)",
      "Bash(hostname:*)",
      "Bash(env:*)",
      "Bash(nm:*)",
      "Bash(ldd:*)",
      "Bash(strings:*)",
      "Bash(objdump:*)",
      "Bash(xxd:*)",
      "Bash(od:*)",
      "Bash(hexyl:*)",
      "Bash(ug:*)",
      "Bash(scc:*)",
      "Bash(dust:*)",
      "Bash(procs:*)",
      "Bash(dysk:*)",
      "Bash(mkdir:*)",
      "Bash(touch:*)",
      "Bash(chmod:*)",
      "Bash(curl:*)",
      "Bash(notify-send:*)",
      "Bash(bear:*)",
      "Bash(compiledb:*)",
      "Bash(trail:*)",
      "Bash(omm:*)",
      "mcp__plugin_context7_context7__resolve-library-id",
      "mcp__plugin_context7_context7__get-library-docs",
      "mcp__plugin_context7_context7__authenticate",
      "mcp__plugin_context7_context7__complete_authentication"
    ]
  },
  "enabledPlugins": {
    "superpowers@claude-plugins-official": true,
    "claude-md-management@claude-plugins-official": true,
    "claude-code-setup@claude-plugins-official": true,
    "code-review@claude-plugins-official": true,
    "microsoft-docs@claude-plugins-official": true,
    "hookify@claude-plugins-official": true,
    "context7@claude-plugins-official": true,
    "github@claude-plugins-official": true,
    "frontend-design@claude-plugins-official": true,
    "workstation-lsp@skills-dir": true,
    "clangd-lsp@claude-plugins-official": false
  }
}
'@
$layers = Join-Path (Join-Path $at.repo 'dotfiles') 'claude'
$claude = Join-Path $at.home '.claude'
$hooks = Join-Path $claude 'hooks'
foreach ($directory in $layers, $hooks) { [void][IO.Directory]::CreateDirectory($directory) }
function Write-Layer([string]$Path, [string]$Text, [string]$Sum) {
    # (Whatever line ends this script came with, the repository's are single line feeds. What is
    # not ASCII stands as its number, so that no encoding can change it on the way here.)
    $content = [regex]::Replace(($Text -replace "`r", '') + "`n", '<U\+([0-9A-F]{4})>', { param($m) [string][char][Convert]::ToInt32($m.Groups[1].Value, 16) })
    if ((Get-Sha256 $Plain.GetBytes($content)) -ne $Sum) { Stop-Here "$([IO.Path]::GetFileName($Path)) in this script is not the repository's: was the script changed on its way here?" }
    [IO.File]::WriteAllText($Path, $content, $Plain)
}
Write-Layer (Join-Path $at.repo 'config.toml') $ConfigToml '2abaf0d14a92875dc3e44d0584d6434a5b984e3bb6452038c9ea13de7ebfa1b0'
Write-Layer (Join-Path $layers 'settings.seed.json') $Seed '7da22b31419196995da9fcc681304c1c42f86c2ff108d766f52beb47f69fd173'
Write-Layer (Join-Path $layers 'settings.enforced.json') $Enforced 'b3584865918cc3344462596f63e0bc370477503bf518c9507a4fa10ffbf25cb9'
# (ws only looks whether these are there and are files: these are not the real ones.)
foreach ($name in 'dangerous-command-guard.sh', 'secret-guard.sh') { [IO.File]::WriteAllText((Join-Path $hooks $name), "# a stand-in`n", $Plain) }
[IO.File]::WriteAllText((Join-Path $claude 'notify.sh'), "# a stand-in`n", $Plain)
$settings = Join-Path $claude 'settings.json'
[IO.File]::WriteAllText($settings, '{"model":"made-up","env":{"MINE":"made-up"},"permissions":{"allow":[]}}' + "`n", $Plain)

# The whole environment of everything that is started below: nothing of this window's is passed on.
# Its PATH is an empty directory. ws goes by USERPROFILE, WS_REPO, WS_STATE_DIR and WS_CONFIG_DIR,
# and without the last three by LOCALAPPDATA and USERPROFILE: all are in the new directory, and so
# are those that it goes by on Linux.
$world = @{
    PATH = $at.none; HOME = $at.home; USERPROFILE = $at.home; LOCALAPPDATA = $at.local; APPDATA = $at.roaming
    TEMP = $at.temp; TMP = $at.temp; TMPDIR = $at.temp
    WS_REPO = $at.repo; WS_STATE_DIR = $at.state; WS_CONFIG_DIR = $at.config
    XDG_STATE_HOME = $at.xdg; XDG_CONFIG_HOME = $at.xdg; XDG_DATA_HOME = $at.xdg; XDG_CACHE_HOME = $at.xdg
}
foreach ($key in $world.Keys) {
    if (-not $world[$key].StartsWith($root + [IO.Path]::DirectorySeparatorChar)) { Stop-Here "$key does not lead into the new directory: nothing was started" }
}
$world.WS_NONINTERACTIVE = '1'
# (What a program needs to be started at all: asked of Windows, and of no variable.)
$windows = [Environment]::SystemDirectory
if ($windows) { $windows = [IO.Path]::GetDirectoryName($windows) }
if ($windows) { $world.SystemRoot = $windows; $world.windir = $windows; $world.SystemDrive = [IO.Path]::GetPathRoot($windows).TrimEnd('\') }

# Starts one of the two programs, with its input closed and its output on a pipe, and a limit.
function Start-Program([string]$Program, [string]$Words, [int]$Seconds) {
    $start = New-Object Diagnostics.ProcessStartInfo
    $start.FileName = $Program
    $start.Arguments = $Words
    $start.WorkingDirectory = $at.run
    $start.UseShellExecute = $false
    $start.CreateNoWindow = $true
    $start.RedirectStandardInput = $true
    $start.RedirectStandardOutput = $true
    $start.RedirectStandardError = $true
    $start.EnvironmentVariables.Clear()
    foreach ($key in $world.Keys) { $start.EnvironmentVariables.Add($key, $world[$key]) }
    if ($start.EnvironmentVariables.Count -ne $world.Count) { Stop-Here 'the environment is not the one that was made here: nothing was started' }
    $process = New-Object Diagnostics.Process
    $process.StartInfo = $start
    try { [void]$process.Start() } catch { Stop-Here "$([IO.Path]::GetFileName($Program)) could not be started (does the endpoint protection refuse it?)" $_.Exception.Message }
    $output = $process.StandardOutput.ReadToEndAsync()
    $errors = $process.StandardError.ReadToEndAsync()
    $process.StandardInput.Close()
    if (-not $process.WaitForExit($Seconds * 1000)) {
        # Ends what was started here: this process, and the ws of this very directory if one is left.
        try { $process.Kill() } catch { Write-Verbose "it had ended: $_" }
        foreach ($one in @(Get-Process -Name 'ws' -ErrorAction SilentlyContinue | Where-Object { (Get-ProgramOf $_) -eq $wsProgram })) { try { $one.Kill() } catch { Write-Verbose "it had ended: $_" } }
        Stop-Here "$([IO.Path]::GetFileName($Program)) had not ended after $Seconds seconds, and was ended"
    }
    $process.WaitForExit()
    return @{ Status = $process.ExitCode; Said = $output.Result + $errors.Result }
}

# Every file and directory of the made-up home, state, configuration and repository: its size,
# attributes, times (to 100 ns), who may use it (as a checksum), and what is in it (as another).
function Get-Seen {
    $lines = New-Object Collections.Generic.List[string]
    foreach ($place in 'home', 'state', 'config', 'repo') {
        foreach ($entry in (Get-Everything $at[$place])) {
            $relative = $entry.FullName.Substring($root.Length + 1)
            $access = Get-Sha256 $Plain.GetBytes((Get-Acl -LiteralPath $entry.FullName).Sddl)
            $size = '-'; $sum = '-'
            if ($entry -is [IO.FileInfo]) { $size = $entry.Length; $sum = Get-Sha256 ([IO.File]::ReadAllBytes($entry.FullName)) }
            $lines.Add(($relative, [int]$entry.Attributes, $size, $entry.CreationTimeUtc.Ticks, $entry.LastWriteTimeUtc.Ticks, $access, $sum) -join '|')
        }
    }
    return , $lines.ToArray()
}

# --- the runs ------------------------------------------------------------------------------------
Add-Line '----- report: ws 0.3.0, nothing to change -----'
$version = Start-Program $wsProgram '--version' 60
if ($version.Status -ne 0 -or $version.Said.Trim() -ne $Says) { Stop-Here "ws --version: status $($version.Status), and it does not say that it is $Says" }
Add-Line $Says
$power = 'unknown'
try {
    [void][Reflection.Assembly]::LoadWithPartialName('System.Windows.Forms')
    $power = [string][Windows.Forms.SystemInformation]::PowerStatus.PowerLineStatus
} catch { Write-Verbose "the power line was not asked: $_" }
$elevated = 'unknown'
try { $elevated = (New-Object Security.Principal.WindowsPrincipal([Security.Principal.WindowsIdentity]::GetCurrent())).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator) } catch { Write-Verbose "not asked: $_" }
# (One that may not be looked at counts as not seen. ws then ends with 3, and that stops this.)
$managed = 'not seen'
if ([IO.Directory]::Exists('C:\Program Files\ClaudeCode')) { $managed = 'seen' }
Add-Line "Windows $([Environment]::OSVersion.Version), PowerShell $($PSVersionTable.PSVersion), $([Environment]::ProcessorCount) CPUs, $($drive.DriveFormat), power line: $power, administrator: $elevated, a directory of managed settings: $managed"

# Only 0 is a success. (3 is "merged, but something stops the hooks that guard Claude Code, or
# may": managed settings can do that, also by being unreadable. ws says which, never what is in it.)
function Assert-Success([int]$Status, [string]$What, [string]$File) {
    if ($Status -eq 3) { Stop-Here "$What ended with 3: ws merged, and says that something stops the guard hooks, or may. That is no success: nothing is timed (its words are in out\$File)" }
    if ($Status -ne 0) { Stop-Here "$What ended with ${Status}: nothing is timed (its words are in out\$File)" }
}
$first = Start-Program $wsProgram 'claude-settings' 60
[IO.File]::WriteAllText((Join-Path $at.out 'first.txt'), $first.Said, $Plain)
Add-Line "first merge: status $($first.Status)"
Assert-Success $first.Status 'the first merge' 'first.txt'
$second = Start-Program $wsProgram 'claude-settings' 60
[IO.File]::WriteAllText((Join-Path $at.out 'second.txt'), $second.Said, $Plain)
Add-Line "nothing to change: status $($second.Status), $($second.Said.Length) characters said"
Assert-Success $second.Status 'the run with nothing to change' 'second.txt'
if ($second.Said.Length) { Stop-Here 'the second run had something to say, so it was not one with nothing to change: nothing is timed (its words are in out\second.txt)' }
$own = Join-Path $at.state 'claude-settings'
if (-not [IO.File]::Exists((Join-Path $own 'permissions.json'))) { Stop-Here 'there is no record after the first merge' }
$copies = @([IO.Directory]::GetFiles((Join-Path $own 'copies'))).Count
if ($copies -ne 1) { Stop-Here "$copies copies after the first merge instead of 1" }

$before = Get-Seen
# (No --ignore-failure: with it the timer says nothing at all of a warmup run that fails. Without it
# the first run that fails, counted or not, ends the timer, and it writes no times.)
$json = Join-Path $at.out 'times.json'
$timerWords = '--style basic -N --warmup {0} --runs {1} --input null --output pipe --export-json "{2}" "\"{3}\" claude-settings" "\"{3}\" --version"' -f $Warmup, $Runs, $json, $wsProgram
$timed = Start-Program $timerProgram $timerWords 240
$after = Get-Seen
[IO.File]::WriteAllLines((Join-Path $at.out 'before.txt'), $before, $Plain)
[IO.File]::WriteAllLines((Join-Path $at.out 'after.txt'), $after, $Plain)
[IO.File]::WriteAllText((Join-Path $at.out 'timer.txt'), $timed.Said, $Plain)
Add-Line "timer: status $($timed.Status)"
if ($timed.Status -ne 0) {
    # (Its words have a path in them, so only this much of them is repeated.)
    if ($timed.Said -match "(claude-settings|--version)' terminated with (.+?) in ((?:the first )?(?:warmup|benchmark) (?:run|iteration \d+))") {
        Stop-Here "the timer ended at a run that failed: $($Matches[1]), $($Matches[2]) in $($Matches[3]). There are no figures (its words are in out\timer.txt)"
    }
    Stop-Here 'the timer did not end well: there are no figures (its words are in out\timer.txt)'
}
if (-not [IO.File]::Exists($json)) { Stop-Here 'the timer wrote no times: there are no figures (its words are in out\timer.txt)' }
$differ = @(Compare-Object $before $after)
if ($differ.Count) { Stop-Here "SOMETHING CHANGED: $($differ.Count) lines differ (out\before.txt, out\after.txt), so these were not runs with nothing to change: there are no figures" }
Add-Line "nothing written, renamed or touched: $($before.Count) entries (settings, record, $copies copy, lock, repository) the same in size, attributes, times, access and content"

function Format-Ms([double]$Value) { return $Value.ToString('0.00', $Invariant) }
# (Defined at the top. $Runs is 100: the 50th and the 51st stand at 49 and 50, and the 95th at 94.)
function Get-Figures($Result, [string]$Name, [int]$Limit) {
    $runsOf = @($Result.measurements)
    if ($runsOf.Count -ne $Runs) { Stop-Here "${Name}: $($runsOf.Count) runs instead of $Runs" }
    $statuses = @($runsOf | ForEach-Object { [string]$_.exit_code } | Group-Object | ForEach-Object { "$($_.Name)x$($_.Count)" }) -join ' '
    $failed = @($runsOf | Where-Object { [string]$_.exit_code -ne '0' }).Count
    if ($failed) { Stop-Here "${Name}: $failed of $Runs runs failed (status x number: $statuses). They are no samples: there are no figures" }
    $times = [double[]]@($runsOf | ForEach-Object { 1000 * [double]$_.time_wall_clock.value })
    $sorted = [double[]]$times.Clone()
    [Array]::Sort($sorted)
    $mean = ($times | Measure-Object -Average).Average
    $processor = ($runsOf | ForEach-Object { 1000 * [double]$_.time_cpu.value } | Measure-Object -Average).Average
    $square = ($times | ForEach-Object { ($_ - $mean) * ($_ - $mean) } | Measure-Object -Average).Average
    $median = ($sorted[$Runs / 2 - 1] + $sorted[$Runs / 2]) / 2
    $p95 = $sorted[$Runs * 95 / 100 - 1]
    $line = '{0}: mean {1} ms, median {2}, sd {3}, p95 {4}, min {5}, max {6}, processor {7}; {8} runs, statuses {9}' -f $Name, (Format-Ms $mean),
    (Format-Ms $median), (Format-Ms ([Math]::Sqrt($square))), (Format-Ms $p95), (Format-Ms $sorted[0]), (Format-Ms $sorted[-1]), (Format-Ms $processor), $Runs, $statuses
    if ($Limit) { $line += "; $(@($times | Where-Object { $_ -ge $Limit }).Count) not under $Limit ms" }
    return @{ Line = $line; Mean = $mean; Each = (@($times | ForEach-Object { Format-Ms $_ }) -join ' ') }
}
$results = @(([IO.File]::ReadAllText($json) | ConvertFrom-Json).results)
if ($results.Count -ne 2) { Stop-Here "the timer has results of $($results.Count) commands instead of 2" }
# (Both are looked at before a figure of either is given.)
$merge = Get-Figures $results[0] 'claude-settings' $Objective
$control = Get-Figures $results[1] '--version' 0
Add-Line $merge.Line
Add-Line $control.Line
Add-Line 'median: the mean of the 50th and 51st of the 100 in order of size; p95: the 95th; sd: of these 100'
Add-Line "extrapolated, not measured: twice the mean is $(Format-Ms (2 * $merge.Mean)) ms. An update of the workstation on Windows starts this command twice; the rest of its path (cmd, mise where) was not run"
Add-Line 'each run of claude-settings, in ms, in order:'
Add-Line $merge.Each
Add-Line 'each run of --version:'
Add-Line $control.Each
Add-Line '----- end of the report -----'
Save-Report
Show ''
Show "Send back what stands between the two lines of dashes. It is also in $(Join-Path $at.out 'report.txt')"
Show "Then, to remove everything that this made: -Remove `"$root`""
