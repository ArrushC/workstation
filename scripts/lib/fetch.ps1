# fetch.ps1 -- the one download-and-verify path for the post-tools install scripts
# (wezterm-nightly.ps1, herdr-app.ps1, kiri.ps1). Each dot-sources it:
#   . (Join-Path $PSScriptRoot 'lib\fetch.ps1')
# It gives them Get-Url, Get-Sha256, Test-Sha256 and Get-WslDistro, and defines nothing
# else: no output, no state. bootstrap.ps1 keeps its own Invoke-CurlRequest (it runs
# before a checkout exists and sends headers).
# Windows PowerShell 5.1 and pwsh; ASCII only (5.1 reads a BOM-less file in the ANSI code
# page). scripts/test-kiri.ps1 and scripts/test-herdr-app.ps1 test these functions.

# curl.exe with bootstrap.ps1's Invoke-CurlRequest flags: retries, and a stalled transfer
# aborts instead of hanging; redirects over https only.
function Get-Url([string]$Uri, [string]$OutFile) {
    $curlArgs = @('--disable', '--fail', '--silent', '--show-error', '--location', '--proto-redir', '=https',
        '--retry', '3', '--retry-delay', '2', '--connect-timeout', '30',
        '--speed-limit', '1', '--speed-time', '60', '--output', $OutFile, '--url', $Uri)
    $ErrorActionPreference = 'Continue'
    $PSNativeCommandUseErrorActionPreference = $false
    $out = & curl.exe @curlArgs 2>&1
    if ($LASTEXITCODE -ne 0) {
        throw "curl.exe exit ${LASTEXITCODE} for ${Uri}: $((@($out) | ForEach-Object { "$_".Trim() }) -join ' ')"
    }
}

# The file's SHA-256 in lower-case hex. Hashes a stream with .NET: Get-FileHash lives in
# a module that doesn't load when 5.1 inherits pwsh 7's PSModulePath.
function Get-Sha256([string]$Path) {
    $stream = [IO.File]::OpenRead($Path)
    try {
        $alg = [Security.Cryptography.SHA256]::Create()
        try { return -join ($alg.ComputeHash($stream) | ForEach-Object { $_.ToString('x2') }) } finally { $alg.Dispose() }
    } finally { $stream.Dispose() }
}

# True when the file's SHA-256 is the expected one (lower-case hex).
function Test-Sha256([string]$Path, [string]$Expected) {
    return (Get-Sha256 $Path) -ceq $Expected
}

# The WSL distros registered for this user (HKCU Lxss; `wsl.exe -l` prints UTF-16).
function Get-WslDistro([string]$Key = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Lxss') {
    if (-not (Test-Path -LiteralPath $Key)) { return @() }
    $names = foreach ($sub in @(Get-ChildItem -LiteralPath $Key)) {
        $n = $sub.GetValue('DistributionName')
        if ($null -ne $n -and "$n") { "$n" }
    }
    return @($names)
}
