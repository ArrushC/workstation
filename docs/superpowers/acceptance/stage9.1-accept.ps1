# Stage 9.1 acceptance in a PowerShell 7 that has loaded the profile. Every status is ws's own.
$ErrorActionPreference = 'Continue'
$t = (New-Item -ItemType Directory (Join-Path $env:TEMP "ws-s91-$(New-Guid)")).FullName
$body = (Get-Command ws -ErrorAction SilentlyContinue).Definition
"profile loaded, ws is a $((Get-Command ws).CommandType); body names ws.py: $($body -match 'ws\.py'); body names the copy by its path: $($body -match 'workstation\\bin\\ws\.exe')"
ws status --json > "$t\status.json"; $s = $LASTEXITCODE; "status exit=$s"
ws reconcile --list > "$t\reconcile.list"; $r = $LASTEXITCODE; "reconcile exit=${r}: $((Get-Content "$t\reconcile.list" -TotalCount 1))"
ws help > "$t\help"; "help exit=$LASTEXITCODE ($(@(Get-Content "$t\help").Count) lines)"
ws complete re > "$t\complete"; "complete exit=${LASTEXITCODE}: $((Get-Content "$t\complete") -join ' ')"
"Tab completion of 'ws re' (the registered completer): $((TabExpansion2 'ws re' 5).CompletionMatches.CompletionText -join ' ')"
ws reconcile --no-such-flag *> $null; "a usage error's exit=$LASTEXITCODE (expect 2)"
ws status --json 'an argument with spaces' > $null 2> "$t\arg.err"; "odd argument exit=$LASTEXITCODE ($(@(Select-String -Path "$t\arg.err" -SimpleMatch 'an argument with spaces').Count) mention(s) of it, whole)"
Push-Location $env:TEMP; ws open --cd (Join-Path $env:USERPROFILE '.config\mise') > $null; "open exit=$LASTEXITCODE now in: $((Get-Location).Path.Replace($env:USERPROFILE, '~'))"; Pop-Location
# wsa only when it is safe: both commands succeeded, the status parses, every managed entry
# is applied, and there is nothing to reconcile. Anything else: not applied.
$all = $null
try {
    $files = @((Get-Content "$t\status.json" -Raw | ConvertFrom-Json -ErrorAction Stop).files)
    if ($files.Count -gt 0 -and @($files | Where-Object { $_.state -ne 'applied' }).Count -eq 0) { $all = $files.Count }
} catch { $all = $null }
$list = @(Get-Content "$t\reconcile.list")
if ($s -eq 0 -and $r -eq 0 -and $all -and $list.Count -eq 1 -and $list[0] -like 'Nothing to reconcile*') {
    wsa *> "$t\wsa.out"; "wsa: all $all entries applied and nothing to reconcile, so it was run: exit=$LASTEXITCODE"
} else {
    "wsa: NOT run (status exit=$s, reconcile exit=$r, all-applied count='$all', list lines=$($list.Count): $($list | Select-Object -First 1))"
}
Remove-Item -Recurse -Force $t
