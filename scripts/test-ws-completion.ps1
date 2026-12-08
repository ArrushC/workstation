# Tests the PowerShell profile's completer for `ws` through PowerShell's own completion
# engine (TabExpansion2), with a real program at the path the profile starts that records
# the arguments it received (New-ArgvRecorder) and prints the candidates it was told to:
#   the words before the cursor reach `ws complete` as typed: a prefix, a flag, a quoted
#   word without its quotes, an empty last word after a space, a word beginning `~` not
#   turned into the home directory, and nothing after the cursor; candidates are offered
#   as the program printed them (LF or CR LF), a name with a space or a quote is put on
#   the line quoted, an empty line is no candidate; a missing program offers nothing and
#   says nothing; the profile holds no list of ws's commands.
# The profile's `ws` function is taken from the profile too: the completer is registered
# for a function, as it is in a real session.
#   -ProfilePath <path>: test another copy of the profile (the one before the correction fails
#   the argument cases: it gave `ws complete` no words at all).
# Nothing outside a temporary directory is read or written: LOCALAPPDATA points into it
# for this process only. Windows PowerShell 5.1 and pwsh; ASCII only.
param([string]$ProfilePath = '')
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'lib\test-helpers.ps1')
if (-not $ProfilePath) { $ProfilePath = Join-Path $PSScriptRoot '..\dotfiles\windows\Documents\PowerShell\Microsoft.PowerShell_profile.ps1.tera' }
$source = [System.IO.File]::ReadAllText($ProfilePath) -replace "`r`n", "`n"

$tmp = New-TestTempDir 'ws-completion-'
$env:LOCALAPPDATA = Join-Path $tmp 'local app data'      # a space, as a real profile path can have
$env:ARGV_RECORDER_DIR = Join-Path $tmp 'recorded'
$null = New-Item -ItemType Directory -Force -Path $env:ARGV_RECORDER_DIR
$pointer = New-ArgvRecorder (Join-Path $env:LOCALAPPDATA 'workstation\bin\ws.exe')
$calls = Join-Path $env:ARGV_RECORDER_DIR 'ws.calls'
$is51 = $PSVersionTable.PSVersion.Major -lt 6

# The profile's ws function and its completer, as the profile has them.
$function = [regex]::Match($source, '(?ms)^function ws \{\n.*?^\}').Value
$from = $source.IndexOf("`nRegister-ArgumentCompleter ")
$to = $source.IndexOf('# --- Per-machine override')
if (-not $function -or $from -lt 0 -or $to -lt $from) { throw "the ws function or its completer was not found in $ProfilePath" }
$completer = $source.Substring($from, $to - $from)
. ([scriptblock]::Create($function))
. ([scriptblock]::Create($completer))

# Complete $Line with the cursor at $At (default: its end), the program printing $Prints.
# Returns what was offered (the text put on the line) and what the program was started with.
function Complete-Line([string]$Line, [int]$At = -1, [string]$Prints = "one`n") {
    if ($At -lt 0) { $At = $Line.Length }
    # A session has no strict mode, and the completer runs in the caller's: off here, so
    # that what is tested is what a session does.
    Set-StrictMode -Off
    [System.IO.File]::WriteAllText((Join-Path $env:ARGV_RECORDER_DIR 'ws.stdout'), $Prints)
    if (Test-Path -LiteralPath $calls) { Remove-Item -LiteralPath $calls }
    $matches_ = @((TabExpansion2 $Line $At).CompletionMatches | ForEach-Object { $_.CompletionText })
    $asked = @(if (Test-Path -LiteralPath $calls) { Get-Content -LiteralPath $calls -Encoding UTF8 })
    [pscustomobject]@{ Offered = [string[]]$matches_; Asked = [string[]]$asked }
}
function Assert-Asked($Result, [string]$Want, [string]$What) {
    Assert ($Result.Asked.Count -eq 1) "${What}: ws was started $($Result.Asked.Count) time(s): $($Result.Asked -join ' ; ')"
    Assert ($Result.Asked[0] -ceq $Want) "${What}: ws was given $($Result.Asked[0]), wanted $Want"
}

Write-Host "ws completion in the PowerShell profile (PowerShell $($PSVersionTable.PSVersion))"

Test-Case 'a prefix reaches ws, and what ws prints is what is offered' {
    $r = Complete-Line 'ws re' -Prints "reconcile`nrecord`nresume`n"
    Assert-Asked $r '[complete][re]' 'ws re'
    Assert (($r.Offered -join ',') -ceq 'reconcile,record,resume') "offered: $($r.Offered -join ',')"
}

Test-Case 'the second word is completed knowing the first' {
    $r = Complete-Line 'ws open al' -Prints "alpha`n"
    Assert-Asked $r '[complete][open][al]' 'ws open al'
    Assert (($r.Offered -join ',') -ceq 'alpha') "offered: $($r.Offered -join ',')"
}

Test-Case 'after a space the last word is empty, and it is given' {
    Assert-Asked (Complete-Line 'ws ') '[complete][]' 'ws<space>'
    Assert-Asked (Complete-Line 'ws open ') '[complete][open][]' 'ws open<space>'
}

Test-Case 'a flag is completed (PowerShell 7; 5.1 does not ask a completer about a word beginning -)' {
    $r = Complete-Line 'ws reconcile --' -Prints "--list`n--json`n"
    if ($is51) {
        Assert ($r.Asked.Count -eq 0) "Windows PowerShell 5.1 asked the completer about a flag: the profile's comment is out of date"
    } else {
        Assert-Asked $r '[complete][reconcile][--]' 'ws reconcile --'
        Assert (($r.Offered -join ',') -ceq '--list,--json') "offered: $($r.Offered -join ',')"
        Assert-Asked (Complete-Line 'ws reconcile --l') '[complete][reconcile][--l]' 'ws reconcile --l'
    }
}

Test-Case 'a quoted word reaches ws without its quotes, open or closed' {
    Assert-Asked (Complete-Line 'ws open "my p') '[complete][open][my p]' 'an open double quote'
    Assert-Asked (Complete-Line "ws open 'my p") '[complete][open][my p]' 'an open single quote'
    Assert-Asked (Complete-Line 'ws open "my project"') '[complete][open][my project]' 'a closed quote, cursor after it'
    Assert-Asked (Complete-Line "ws open 'it''") "[complete][open][it']" 'a doubled quote inside single quotes'
    Assert-Asked (Complete-Line 'ws open "my project" a') '[complete][open][my project][a]' 'a quoted word before the one completed'
}

Test-Case 'a word with a quote in it, or ending in a backslash, reaches ws whole (the 5.1 argument string)' {
    Assert-Asked (Complete-Line "ws open 'a`"b' x") '[complete][open][a"b][x]' 'a double quote inside a word'
    Assert-Asked (Complete-Line "ws open 'a b\' x") '[complete][open][a b\][x]' 'a space and a trailing backslash'
    Assert-Asked (Complete-Line "ws open 'a\`"b\\' x") '[complete][open][a\"b\\][x]' 'backslashes before a quote and at the end'
    Assert-Asked (Complete-Line "ws open '' x") '[complete][open][][x]' 'an empty word in the middle'
}

Test-Case 'a name with a space or a quote is put on the line quoted; a plain one is not' {
    $names = 'alpha', 'my project', "it's", 'a;b', 'x$y', 'p(1)', 'c,d', 'e&f', 'g|h', '#i', '@j', 'k`l', 'm"n', ('caf' + [char]0xE9), ('it' + [char]0x2019 + 's')
    $r = Complete-Line 'ws open ' -Prints (($names -join "`n") + "`n")
    Assert ($r.Offered.Count -eq $names.Count) "offered $($r.Offered.Count) of $($names.Count): $($r.Offered -join ',')"
    Assert ($r.Offered[0] -ceq 'alpha' -and $r.Offered[1] -ceq "'my project'" -and $r.Offered[2] -ceq "'it''s'") "offered: $($r.Offered -join ',')"
    # What is put on the line is read back by PowerShell as the name itself, each of them
    # (a name that is not ASCII too: ws writes UTF-8).
    for ($i = 0; $i -lt $names.Count; $i++) {
        $back = & ([scriptblock]::Create("Write-Output $($r.Offered[$i])"))
        Assert ($back -ceq $names[$i]) "$($names[$i]) was put on the line as $($r.Offered[$i]) and read back as $back"
    }
}

Test-Case 'a word beginning ~ reaches ws as typed, not as the home directory' {
    $r = Complete-Line 'ws edit ~/.g' -Prints "~/.gitconfig`n"
    Assert-Asked $r '[complete][edit][~/.g]' 'ws edit ~/.g'
    Assert (($r.Offered -join ',') -ceq '~/.gitconfig') "offered: $($r.Offered -join ',')"
    Assert-Asked (Complete-Line 'ws edit ~') '[complete][edit][~]' 'ws edit ~'
}

Test-Case 'only what is before the cursor is given' {
    Assert-Asked (Complete-Line 'ws re --list' -At 5) '[complete][re]' 'the cursor at the end of the first word'
    Assert-Asked (Complete-Line 'ws rec --list' -At 5) '[complete][re]' 'the cursor inside a word'
    Assert-Asked (Complete-Line 'ws  --list' -At 3) '[complete][]' 'the cursor in a gap before a later word'
    Assert-Asked (Complete-Line 'Write-Output x; ws re') '[complete][re]' 'ws after another statement'
}

Test-Case 'CR LF and LF output are the same candidates; an empty line is none' {
    $lf = Complete-Line 'ws re' -Prints "reconcile`nrecord`n"
    $crlf = Complete-Line 'ws re' -Prints "reconcile`r`nrecord`r`n"
    Assert (($lf.Offered -join ',') -ceq 'reconcile,record') "LF: $($lf.Offered -join ',')"
    Assert (($crlf.Offered -join ',') -ceq 'reconcile,record') "CR LF: $($crlf.Offered -join ',')"
    $none = Complete-Line 'ws edit zz' -Prints "`n"
    Assert-Asked $none '[complete][edit][zz]' 'an empty answer'
    Assert (@($none.Offered | Where-Object { $_ -eq '' -or $_ -eq "''" }).Count -eq 0) "an empty line was offered: $($none.Offered -join ',')"
}

Test-Case 'what ws says on stderr, and a failing exit, do not reach the session' {
    # In a PowerShell of its own, so that what the program writes to stderr would be seen
    # on that process's stderr if the completer let it through (in this process it would
    # go straight to the terminal, past every redirection here).
    [System.IO.File]::WriteAllText((Join-Path $env:ARGV_RECORDER_DIR 'ws.stdout'), "reconcile`n")
    [System.IO.File]::WriteAllText((Join-Path $env:ARGV_RECORDER_DIR 'ws.stderr'), ("ws: projects.toml: bad (ignored)`n" * 2000))
    [System.IO.File]::WriteAllText((Join-Path $env:ARGV_RECORDER_DIR 'ws.exit'), '3')
    $session = Join-Path $tmp 'session.ps1'
    [System.IO.File]::WriteAllText($session, ($function + "`n" + $completer + "`n" + @'
$global:LASTEXITCODE = 0
$offered = (TabExpansion2 'ws re' 5).CompletionMatches | ForEach-Object { $_.CompletionText }
"offered=$($offered -join ',') exit=$global:LASTEXITCODE"
'@))
    try {
        $shell = (Get-Process -Id $PID).Path
        $errFile = Join-Path $tmp 'session.err'
        $said = @(& $shell -NoProfile -ExecutionPolicy Bypass -File $session 2> $errFile)
        $err = if (Test-Path -LiteralPath $errFile) { [System.IO.File]::ReadAllText($errFile) } else { '' }
        Assert (($said -join '|') -ceq 'offered=reconcile exit=0') "the session printed: $($said -join '|')"
        Assert ($err -notmatch 'projects\.toml') "the program's stderr reached the session's: $($err.Substring(0, [Math]::Min(200, $err.Length)))"
    } finally {
        Remove-Item -LiteralPath (Join-Path $env:ARGV_RECORDER_DIR 'ws.stderr'), (Join-Path $env:ARGV_RECORDER_DIR 'ws.exit') -ErrorAction SilentlyContinue
    }
}

Test-Case 'a ws that does not answer is stopped at the bound, and nothing is offered' {
    # The stand-in waits 60 seconds; the bound is set to half a second for this case.
    [System.IO.File]::WriteAllText((Join-Path $env:ARGV_RECORDER_DIR 'ws.sleep'), '60')
    $env:WS_COMPLETE_TIMEOUT_MS = '500'
    try {
        $watch = [System.Diagnostics.Stopwatch]::StartNew()
        $r = Complete-Line 'ws re' -Prints "reconcile`n"
        $watch.Stop()
        Assert-Asked $r '[complete][re]' 'the ws that hangs'
        Assert ($watch.Elapsed.TotalSeconds -lt 20) "completion took $([int]$watch.Elapsed.TotalSeconds) s: the bound did not hold"
        Assert ('reconcile' -notin $r.Offered) "offered from a ws that was stopped: $($r.Offered -join ',')"
        # The stand-in is gone, not left waiting out its minute.
        Start-Sleep -Milliseconds 300
        $left = @(if ($env:OS -eq 'Windows_NT') {
                Get-Process -Name ws -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $pointer } | ForEach-Object { "ws.exe $($_.Id)" }
            } else {
                & ps -eo args | Where-Object { $_ -like "*$pointer*" }
            })
        Assert ($left.Count -eq 0) "still running after the bound: $($left -join ' ; ')"
    } finally {
        Remove-Item Env:WS_COMPLETE_TIMEOUT_MS -ErrorAction SilentlyContinue
        Remove-Item -LiteralPath (Join-Path $env:ARGV_RECORDER_DIR 'ws.sleep') -ErrorAction SilentlyContinue
    }
    # And the next completion works: nothing was left holding the program or its streams.
    $next = Complete-Line 'ws re' -Prints "reconcile`n"
    Assert (($next.Offered -join ',') -ceq 'reconcile') "after a stopped ws: $($next.Offered -join ',')"
}

Test-Case 'a ws that cannot be started offers nothing and says nothing' {
    $bytes = [System.IO.File]::ReadAllBytes($pointer)
    try {
        [System.IO.File]::WriteAllText($pointer, 'not a program')
        if ($env:OS -ne 'Windows_NT') { & chmod -x $pointer }
        $said = @(& { Complete-Line 'ws re' } 2>&1)
        Assert ($said.Count -eq 1) "something was written: $($said | Out-String)"
        Assert ('one' -notin $said[-1].Offered) "offered: $($said[-1].Offered -join ',')"
    } finally {
        [System.IO.File]::WriteAllBytes($pointer, $bytes)
        if ($env:OS -ne 'Windows_NT') { & chmod +x $pointer }
    }
    $next = Complete-Line 'ws re' -Prints "reconcile`n"
    Assert (($next.Offered -join ',') -ceq 'reconcile') "after a ws that could not start: $($next.Offered -join ',')"
}

Test-Case 'the profile keeps no list of ws commands' {
    foreach ($name in 'reconcile', 'resume', 'services', '--backups', '--merge') {
        Assert (-not $completer.Contains($name)) "the completer names $name"
    }
}

Test-Case 'with no ws there, nothing is offered by it and nothing is said' {
    Remove-Item -LiteralPath $pointer
    $said = @(& { Complete-Line 'ws re' } 2>&1)
    $r = $said[-1]
    Assert ($said.Count -eq 1) "something was written: $($said | Out-String)"
    Assert ($r.Asked.Count -eq 0) 'something was started'
    Assert ('reconcile' -notin $r.Offered -and 'one' -notin $r.Offered) "offered: $($r.Offered -join ',')"
}

Remove-Item -LiteralPath $tmp -Recurse -Force -ErrorAction SilentlyContinue
Complete-Test 'ws completion'
