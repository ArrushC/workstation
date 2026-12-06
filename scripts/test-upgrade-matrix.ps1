#Requires -Version 7.0
# test-upgrade-matrix.ps1 - the Windows twin of scripts/test-upgrade-matrix.sh: an update
# started from an old revision of this checkout reaches `mise bootstrap` exactly once, in the
# tip's own update entry, and dispatches nothing twice.
#
# The one contract across history: update.ps1 pulls, then re-runs the *pulled* copy of itself
# (-Pulled), and that copy does the rest. This runs the real scripts/update.ps1 of each
# revision below in a scratch directory, against a scratch origin whose tip is this tree as
# it is now, with the real git and two stand-ins that only record how they were called:
#   - `mise` (first on PATH), so no tool is installed and no dotfile is applied
#   - the tip's bootstrap.ps1, which an ordinary update calls afterwards for its maintenance
#     pass (fonts, terminal integrations): the real one would change the machine it runs on
#
# For each start revision, and on Windows under both PowerShell 7 and Windows PowerShell 5.1
# (an update begun by an old checkout's task is still on powershell.exe):
#   - the update succeeds, and the checkout ends at the tip
#   - `mise bootstrap` is reached exactly once, with the checkout already at the tip
#   - the maintenance pass is called exactly once, after it
#   - nothing was asked twice
#
# Nothing here touches the profile it runs in: every path is under a temporary directory.
# Only each revision's tree is needed, so a shallow clone fetches what it lacks. CI's
# windows-http job runs it; it also runs on Linux under pwsh (one shell), which is how it
# is tried before a push.
[Diagnostics.CodeAnalysis.SuppressMessageAttribute('PSAvoidUsingWriteHost', '', Justification = 'A test that reports to the console.')]
param()
$ErrorActionPreference = 'Stop'
$Root = Split-Path -Parent $PSScriptRoot
$T = Join-Path ([IO.Path]::GetTempPath()) ("ws-matrix-" + [guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Force $T | Out-Null
$script:Pass = 0
$script:Fail = 0

# Full commit ids: a shallow clone can fetch a commit by its whole id and by nothing shorter.
$Revisions = [ordered]@{
    '16f20ec2b6ff8fa94d9006d8ee15a2c324d4d84a' = 'update.ps1 first re-runs its pulled copy'
    '8e5272506625f23eb33323893aa73f0a361fe78a' = 'the maintenance pass added'
    '732c56bca3ef57f59589e6945fc4616392eff474' = 'the last revision before the ws program'
    '8ea1913d8895ef3bf0ef7aa020e66e15eee6c3fe' = 'stage 1, the forwarder'
    '461701389654b2d334b71a665f8e866ef428ea87' = 'stage 7.1, the gate and the pointer'
    '762ce8b7226b3c4eb8ad2c3a3fdfd3f7ccb41c02' = 'the first production pin (0.1.6)'
    'fa95987bdd86626c814634b716977b555c769d7a' = 'the 0.1.7 pin, hooks still through the Python'
    'a4a2bb410e426cc052a53db7427b24f58bc60ce8' = 'stage 8, hooks through the binary'
}

function Test-That([string]$Name, [bool]$Holds) {
    if ($Holds) { $script:Pass++ } else { $script:Fail++; Write-Host "FAIL: $Name" }
}

$NoHooks = Join-Path $T 'no-hooks'
New-Item -ItemType Directory -Force $NoHooks | Out-Null
function Invoke-Git {
    & git -c user.name=matrix -c user.email=matrix@example.invalid -c init.defaultBranch=main `
        -c commit.gpgsign=false -c core.autocrlf=false -c "core.hooksPath=$NoHooks" @args
    if ($LASTEXITCODE -ne 0) { throw "git $($args -join ' ') failed ($LASTEXITCODE)" }
}

# The stand-ins. Each appends one line: what it is, its arguments, the checkout's HEAD.
$Bin = Join-Path $T 'bin'
New-Item -ItemType Directory -Force $Bin | Out-Null
$Recorder = Join-Path $Bin 'record.ps1'
Set-Content -LiteralPath $Recorder -Encoding utf8 -Value @'
$what, $rest = $args
$head = (& git -C $env:MATRIX_REPO rev-parse HEAD 2>$null)
Add-Content -LiteralPath $env:MATRIX_LOG -Value "$what $($rest -join ' ')|head=$head"
exit 0
'@
$Pwsh = (Get-Process -Id $PID).Path
if ($IsWindows) {
    Set-Content -LiteralPath (Join-Path $Bin 'mise.cmd') -Encoding ascii -Value "@echo off`r`n`"$Pwsh`" -NoProfile -ExecutionPolicy Bypass -File `"$Recorder`" mise %*`r`n"
} else {
    $stand = Join-Path $Bin 'mise'
    Set-Content -LiteralPath $stand -Value "#!/bin/sh`nexec `"$Pwsh`" -NoProfile -File `"$Recorder`" mise `"`$@`"`n"
    & chmod +x $stand
}
$LauncherStandIn = "& `"$Pwsh`" -NoProfile -ExecutionPolicy Bypass -File `"$Recorder`" bootstrap.ps1 @args`nexit 0`n"

# This tree as it is now, as a directory, with the launcher replaced by its stand-in.
$Tip = Join-Path $T 'tip'
New-Item -ItemType Directory -Force $Tip | Out-Null
foreach ($file in (& git -C $Root ls-files -co --exclude-standard)) {
    $from = Join-Path $Root $file
    if (-not (Test-Path -LiteralPath $from -PathType Leaf)) { continue }
    $to = Join-Path $Tip $file
    New-Item -ItemType Directory -Force (Split-Path -Parent $to) | Out-Null
    Copy-Item -LiteralPath $from -Destination $to
}
Set-Content -LiteralPath (Join-Path $Tip 'bootstrap.ps1') -Value $LauncherStandIn

$Shells = @($Pwsh)
if ($IsWindows) { $Shells += (Join-Path $env:SystemRoot 'System32\WindowsPowerShell\v1.0\powershell.exe') }
$Skipped = @()

try {
    foreach ($id in $Revisions.Keys) {
        $rev = $id.Substring(0, 7)
        & git -C $Root cat-file -e "$id^{tree}" 2>$null
        if ($LASTEXITCODE -ne 0) { & git -C $Root fetch -q --depth=1 origin $id 2>$null }
        & git -C $Root cat-file -e "$id^{tree}" 2>$null
        if ($LASTEXITCODE -ne 0) { $Skipped += $rev; continue }

        # An origin whose history is two commits: that revision's tree, then this tree.
        $case = Join-Path $T $rev
        $work = Join-Path $case 'work'
        New-Item -ItemType Directory -Force $work | Out-Null
        $tar = Join-Path $case 'old.tar'
        Invoke-Git -C $Root archive --format=tar -o $tar $id
        & tar -xf $tar -C $work
        if ($LASTEXITCODE -ne 0) { throw "tar failed for $rev" }
        Invoke-Git -C $work init -q
        Invoke-Git -C $work add -A -f .
        Invoke-Git -C $work commit -q -m "old: $rev"
        $old = (& git -C $work rev-parse HEAD)
        Get-ChildItem -LiteralPath $work -Force | Where-Object { $_.Name -ne '.git' } | Remove-Item -Recurse -Force
        Copy-Item -Path (Join-Path $Tip '*') -Destination $work -Recurse -Force
        Get-ChildItem -LiteralPath $Tip -Force -Hidden | ForEach-Object { Copy-Item -LiteralPath $_.FullName -Destination $work -Recurse -Force }
        Invoke-Git -C $work add -A -f .
        Invoke-Git -C $work commit -q -m 'tip'
        $tipCommit = (& git -C $work rev-parse HEAD)
        $origin = Join-Path $case 'origin.git'
        Invoke-Git clone -q --bare $work $origin

        foreach ($shell in $Shells) {
            $shellName = [IO.Path]::GetFileNameWithoutExtension($shell)
            $name = "$rev ($($Revisions[$id])) under $shellName"
            # The host: a checkout still at the old revision, with origin ahead of it.
            $profileDir = Join-Path $case "home-$shellName"
            $repo = Join-Path $profileDir '.config/mise'
            New-Item -ItemType Directory -Force (Split-Path -Parent $repo) | Out-Null
            Invoke-Git clone -q $origin $repo
            Invoke-Git -C $repo reset -q --hard $old
            $log = Join-Path $case "calls-$shellName.log"
            Set-Content -LiteralPath $log -Value $null

            $saved = @{ PATH = $env:PATH; USERPROFILE = $env:USERPROFILE; HOME = $env:HOME }
            try {
                $env:PATH = $Bin + [IO.Path]::PathSeparator + $env:PATH
                $env:USERPROFILE = $profileDir
                $env:HOME = $profileDir
                $env:MATRIX_LOG = $log
                $env:MATRIX_REPO = $repo
                $env:GIT_CONFIG_GLOBAL = Join-Path $T 'no-gitconfig'
                $out = & $shell -NoProfile -ExecutionPolicy Bypass -File (Join-Path $repo 'scripts/update.ps1') 2>&1
                $rc = $LASTEXITCODE
            } finally {
                $env:PATH = $saved.PATH; $env:USERPROFILE = $saved.USERPROFILE; $env:HOME = $saved.HOME
                Remove-Item Env:MATRIX_LOG, Env:MATRIX_REPO, Env:GIT_CONFIG_GLOBAL -ErrorAction SilentlyContinue
            }

            $calls = @(Get-Content -LiteralPath $log | Where-Object { $_ })
            $boots = @($calls | Where-Object { $_ -match '^mise .*\bbootstrap\b' })
            $passes = @($calls | Where-Object { $_ -match '^bootstrap\.ps1 ' })
            $asked = @($calls | ForEach-Object { ($_ -split '\|head=')[0] })
            Test-That "${name}: the update succeeds (exit $rc)" ($rc -eq 0)
            Test-That "${name}: mise bootstrap is reached exactly once (got $($boots.Count))" ($boots.Count -eq 1)
            Test-That "${name}: it is the dotfiles and tools bootstrap for this profile" (
                $boots.Count -eq 1 -and $boots[0] -match '^mise -C .* bootstrap --only dotfiles,tools --yes\|')
            Test-That "${name}: bootstrap runs with the checkout at the tip" (
                $boots.Count -eq 1 -and $boots[0].EndsWith("|head=$tipCommit"))
            Test-That "${name}: the maintenance pass is called exactly once (got $($passes.Count))" (
                $passes.Count -eq 1 -and $passes[0] -match '-MaintenanceOnly')
            Test-That "${name}: the maintenance pass comes after the bootstrap" (
                $boots.Count -eq 1 -and $passes.Count -eq 1 -and [array]::IndexOf($calls, $boots[0]) -lt [array]::IndexOf($calls, $passes[0]))
            Test-That "${name}: nothing is asked twice" (@($asked | Group-Object | Where-Object Count -gt 1).Count -eq 0)
            Test-That "${name}: the checkout ends at the tip" ((& git -C $repo rev-parse HEAD) -eq $tipCommit)
            Test-That "${name}: the tip's hook script is in place" (
                (Test-Path -LiteralPath (Join-Path $repo 'scripts/ws-dotfiles-snapshot.ps1')) -and
                ((Get-FileHash -LiteralPath (Join-Path $repo 'scripts/ws-dotfiles-snapshot.ps1')).Hash -eq
                (Get-FileHash -LiteralPath (Join-Path $Root 'scripts/ws-dotfiles-snapshot.ps1')).Hash))
            if ($rc -ne 0 -or $boots.Count -ne 1 -or $passes.Count -ne 1) {
                $out | ForEach-Object { Write-Host "    out: $_" }
                $calls | ForEach-Object { Write-Host "    log: $_" }
            }
        }
    }
} finally {
    Remove-Item -Recurse -Force $T -ErrorAction SilentlyContinue
}

if ($Skipped.Count -gt 0) {
    if ($env:CI) { Write-Host "FAIL: could not get the tree of: $($Skipped -join ' ')"; $script:Fail++ }
    else { Write-Host "skipped (revision not in this clone and could not be fetched): $($Skipped -join ' ')" }
}
if ($script:Fail -eq 0) { Write-Host "all $($script:Pass) Windows upgrade-matrix checks passed"; exit 0 }
Write-Host "$($script:Fail) of $($script:Pass + $script:Fail) Windows upgrade-matrix checks failed"
exit 1
